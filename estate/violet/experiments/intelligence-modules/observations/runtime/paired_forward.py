"""Observe two resident CPU checkpoints on the same frozen XSum text."""

from contextlib import contextmanager
from hashlib import file_digest, sha256
import inspect
import json
from collections.abc import Mapping
import multiprocessing
import os
from pathlib import Path
import resource
import sys
from time import monotonic_ns, process_time_ns

ARMS = ("gpt2", "mamba-130m")
PHASES = ("no_hook", "with_hooks")


def await_message(connection):
    if not connection.poll(90):
        raise TimeoutError("paired forward synchronization exceeded 90 seconds")
    return connection.recv()


def tensor_summary(torch, tensor, label):
    values = tensor.detach()
    flat = values.reshape(-1)
    count = min(64, flat.numel())
    indices = torch.arange(count, device=flat.device) * flat.numel() // max(1, count)
    sample = flat.index_select(0, indices).contiguous().view(torch.uint8)
    finite = bool(torch.isfinite(values).all())
    return {
        "label": label, "shape": list(values.shape), "dtype": str(values.dtype),
        "numel": values.numel(), "finite": finite,
        "l2_norm": torch.linalg.vector_norm(values.float()).item() if finite else None,
        "sample_sha256": sha256(sample.numpy().tobytes()).hexdigest(),
        "sample_count": count,
    }


def tensor_leaves(torch, value, label):
    if isinstance(value, torch.Tensor):
        yield value, label
    elif isinstance(value, Mapping):
        for name, item in value.items():
            yield from tensor_leaves(torch, item, f"{label}.{name}")
    elif isinstance(value, (tuple, list)):
        for index, item in enumerate(value):
            yield from tensor_leaves(torch, item, f"{label}.{index}")


def forward_hooks(torch, model, checkpoint_names):
    stages = {}
    active = {}
    handles = []
    aliases = {}
    for name, parameter in model.named_parameters(remove_duplicate=False):
        if name in checkpoint_names:
            aliases.setdefault(id(parameter), []).append(name)

    def before(module, args, kwargs, *, path):
        active[path].append(monotonic_ns())

    def after(module, args, kwargs, result, *, path):
        end = monotonic_ns()
        start = active[path].pop()
        stage = stages[path]
        stage["calls"] += 1
        if stage["calls"] == 1:
            stage["first_call"] = {
                "start_ns": start, "end_ns": end,
                "input": [tensor_summary(torch, tensor, label)
                          for tensor, label in tensor_leaves(torch, (args, kwargs), "input")],
                "output": [tensor_summary(torch, tensor, label)
                           for tensor, label in tensor_leaves(torch, result, "output")],
            }

    from functools import partial
    for path, module in model.named_modules():
        parameters = [(f"{path}.{name}" if path else name, parameter)
                      for name, parameter in module.named_parameters(recurse=False)]
        stages[path] = {
            "path": path, "class": type(module).__qualname__,
            "implementation": type(module).__module__,
            "calls": 0, "parameter_names": [name for name, _ in parameters],
            "checkpoint_parameter_names": {
                name: aliases.get(id(parameter), []) for name, parameter in parameters
            },
        }
        active[path] = []
        handles.append(module.register_forward_pre_hook(partial(before, path=path), with_kwargs=True))
        handles.append(module.register_forward_hook(partial(after, path=path), with_kwargs=True))
    return stages, handles


@contextmanager
def trace_modules(torch, model, checkpoint_names):
    stages, handles = forward_hooks(torch, model, checkpoint_names)
    try:
        yield stages
    finally:
        for handle in handles:
            handle.remove()


def timed_forward(model, teacher, connection, phase):
    connection.send(phase)
    if await_message(connection) != phase:
        raise ValueError("unexpected paired forward release")
    cpu_start = process_time_ns()
    start = monotonic_ns()
    logits = model(input_ids=teacher, use_cache=False).logits
    end = monotonic_ns()
    usage = resource.getrusage(resource.RUSAGE_SELF)
    return logits, {
        "start_ns": start, "end_ns": end, "wall_ns": end - start,
        "process_cpu_ns": process_time_ns() - cpu_start,
        "process_rss_high_water_bytes_at_finish": usage.ru_maxrss * 1024,
    }


def arm_worker(arm, cpus, connection):
    started = monotonic_ns()
    os.sched_setaffinity(0, cpus)
    import torch
    import transformers
    from safetensors import safe_open
    from transformers import AutoModelForCausalLM, AutoTokenizer

    torch.set_num_threads(len(cpus))
    torch.set_num_interop_threads(1)
    torch.use_deterministic_algorithms(True)
    torch.manual_seed(0)
    row = json.loads(Path("/fixture/prefix.json").read_text())
    text = row["case"]["text"]
    checkpoint = f"/checkpoints/{arm}"
    config = {"attn_implementation": "eager"} if arm == "gpt2" else {"use_mambapy": False}
    load_start = monotonic_ns()
    model = AutoModelForCausalLM.from_pretrained(
        checkpoint, torch_dtype=torch.float32, local_files_only=True,
        trust_remote_code=False, use_safetensors=True, **config,
    ).eval()
    tokenizer = AutoTokenizer.from_pretrained(
        checkpoint, local_files_only=True, trust_remote_code=False,
    )
    loaded = monotonic_ns()
    token_ids = tokenizer.encode(text, add_special_tokens=False)
    if tokenizer.decode(token_ids, clean_up_tokenization_spaces=False) != text:
        raise ValueError("checkpoint tokenizer did not round-trip the frozen prefix")
    if not 1 <= len(token_ids) <= 1024:
        raise ValueError("prefix exceeds the common token-position cap")
    bos = model.config.bos_token_id
    teacher = torch.tensor([[bos, *token_ids[:-1]]], dtype=torch.long)
    targets = torch.tensor(token_ids, dtype=torch.long)
    with safe_open(f"{checkpoint}/model.safetensors", framework="pt") as weights:
        checkpoint_names = set(weights.keys())

    with torch.inference_mode():
        model(input_ids=torch.tensor([[bos] * 32]), use_cache=False)
        baseline, no_hook = timed_forward(model, teacher, connection, "no_hook")
        with trace_modules(torch, model, checkpoint_names) as stages:
            traced, with_hooks = timed_forward(model, teacher, connection, "with_hooks")
        exact_equal = torch.equal(baseline, traced)
        baseline_hash = sha256(memoryview(baseline.numpy())).hexdigest()
        traced_hash = sha256(memoryview(traced.numpy())).hexdigest()
        token_nll = torch.nn.functional.cross_entropy(baseline[0], targets, reduction="none")
        nll = token_nll.sum(dtype=torch.float64).item()

    with open(inspect.getfile(type(model)), "rb") as implementation:
        implementation_sha = file_digest(implementation, "sha256").hexdigest()
    usage = resource.getrusage(resource.RUSAGE_SELF)
    finished = monotonic_ns()
    connection.send({
        "module_id": arm, "bundle_id": arm, "checkpoint_id": arm,
        "status": "measured" if exact_equal and baseline_hash == traced_hash else "parity_failed",
        "task": "teacher-forced next-token likelihood on the first 512-GPT-2-token XSum text projection",
        "execution_boundary": "CPU FP32 batch one, frozen checkpoint, native forward, KV/SSM cache off",
        "runtime": {
            "torch": torch.__version__, "transformers": transformers.__version__,
            "model_class": type(model).__qualname__, "model_source_sha256": implementation_sha,
            "intra_op_threads": torch.get_num_threads(), "inter_op_threads": torch.get_num_interop_threads(),
            "logical_cpu_affinity": sorted(os.sched_getaffinity(0)),
            "backend": "eager attention" if arm == "gpt2" else "sequential selective scan",
        },
        "input": {
            "case_id": row["id"], "prefix_sha256": sha256(text.encode()).hexdigest(),
            "prefix_utf8_bytes": len(text.encode()), "positions": len(token_ids),
            "token_ids_int64_native_sha256": sha256(memoryview(targets.numpy())).hexdigest(),
        },
        "timing": {
            "process_start_monotonic_ns": started, "load_start_monotonic_ns": load_start,
            "loaded_monotonic_ns": loaded, "no_hook": no_hook, "with_hooks": with_hooks,
            "process_finish_monotonic_ns": finished, "process_wall_ns": finished - started,
        },
        "peak_rss_bytes": usage.ru_maxrss * 1024,
        "output": {"nll_nats": nll, "mean_token_nll_nats": nll / len(token_ids),
                   "logits_shape": list(baseline.shape), "dtype": str(baseline.dtype)},
        "output_parity": {
            "exact_equal": exact_equal, "unhooked_sha256": baseline_hash, "hooked_sha256": traced_hash,
            "comparison": "all logits, torch.equal and SHA-256 of contiguous native float32 values",
        },
        "stages": list(stages.values()),
    })


def main():
    context = multiprocessing.get_context("fork")
    children = []
    try:
        for arm, cpu_list in zip(ARMS, sys.argv[1:], strict=True):
            parent, child = context.Pipe()
            cpus = {int(cpu) for cpu in cpu_list.split(",")}
            process = context.Process(target=arm_worker, args=(arm, cpus, child), name=arm)
            process.start()
            child.close()
            children.append((process, parent))

        releases = {}
        for phase in PHASES:
            for _, connection in children:
                if await_message(connection) != phase:
                    raise ValueError("paired forward failed to rendezvous")
            releases[phase] = monotonic_ns()
            for _, connection in children:
                connection.send(phase)
        results = [await_message(connection) for _, connection in children]
        for process, _ in children:
            process.join(timeout=10)
            if process.exitcode != 0:
                raise ValueError(f"{process.name} exited with {process.exitcode}")
        print(json.dumps({"releases": releases, "results": results}, allow_nan=False))
    finally:
        for process, connection in children:
            connection.close()
            if process.is_alive():
                process.kill()
            process.join()


if __name__ == "__main__":
    main()
