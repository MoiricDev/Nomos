"""Replay the terminal evidence and join measured model paths to stored tensor keys."""

from argparse import ArgumentParser
from hashlib import file_digest
import json
from math import isfinite, prod
from pathlib import Path

PHASES = ("no_hook", "with_hooks")


def read(path):
    return json.loads(path.read_bytes())


def digest(path):
    with path.open("rb") as stream:
        return file_digest(stream, "sha256").hexdigest()


def weight_header(path):
    with path.open("rb") as stream:
        size = int.from_bytes(stream.read(8), "little")
        if not 0 < size <= 1024 * 1024:
            raise ValueError("unexpected safetensors header length")
        keys = json.loads(stream.read(size))
    keys.pop("__metadata__", None)
    return keys


def weight_links(result, checkpoint_keys, config):
    gpt2 = result["bundle_id"] == "gpt2"
    live = {
        name: aliases
        for stage in result["stages"] if stage["calls"]
        for name, aliases in stage["checkpoint_parameter_names"].items()
    }
    if gpt2:
        # The pinned Transformers loader adds transformer. for base-model keys.
        # GPT2LMHeadModel ties the head to the word embedding.
        live = {
            name: ["wte.weight" if name == "lm_head.weight" else name.removeprefix("transformer.")]
            for name in live
        }
    stored = {alias for aliases in live.values() for alias in aliases}
    model_buffers = set(checkpoint_keys) - stored
    expected_buffers = {f"h.{layer}.attn.bias" for layer in range(config["n_layer"])} if gpt2 else set()
    assert stored <= checkpoint_keys.keys() and model_buffers == expected_buffers
    assert all(key["dtype"] == "F32" for key in checkpoint_keys.values())
    assert all(checkpoint_keys[name]["shape"] == [1, 1, config["n_positions"], config["n_positions"]]
               for name in model_buffers)
    return {
        "live_to_checkpoint": dict(sorted(live.items())),
        "learned_checkpoint_keys": len(stored),
        "unjoined_legacy_buffer_keys": sorted(model_buffers),
        "method": ("Transformers base-model key prefix and tied word embedding, checked against the literal header"
                   if gpt2 else "Parameter identity and literal names recorded at runtime"),
    }


def verify_arm(result, cohort, checkpoint):
    arm = result["bundle_id"]
    assert result["source_revision"] == cohort["source_revision"]
    assert result["input"]["case_id"] == cohort["fixture"]["case_id"]
    assert result["input"]["prefix_sha256"] == cohort["fixture"]["prefix_sha256"]
    parity = result["output_parity"]
    assert parity["exact_equal"] and parity["unhooked_sha256"] == parity["hooked_sha256"]
    config = read(checkpoint / "config.json")
    positions = result["input"]["positions"]
    assert result["output"]["logits_shape"] == [1, positions, config["vocab_size"]]
    links = weight_links(result, weight_header(checkpoint / "model.safetensors"), config)
    stage_map = {stage["path"]: stage for stage in result["stages"]}
    interval = result["timing"]["with_hooks"]
    calls = tensor_records = 0
    for stage in stage_map.values():
        if not stage["calls"]:
            continue
        calls += stage["calls"]
        sample = stage["first_call"]
        assert interval["start_ns"] <= sample["start_ns"] <= sample["end_ns"] <= interval["end_ns"]
        for item in (*sample["input"], *sample["output"]):
            assert item["numel"] == prod(item["shape"])
            assert item["sample_count"] == min(64, item["numel"])
            assert item["finite"] and isfinite(item["l2_norm"]) and item["l2_norm"] >= 0
            assert len(bytes.fromhex(item["sample_sha256"])) == 32
            tensor_records += 1
    if arm == "gpt2":
        for index in range(config["n_layer"]):
            stage = stage_map[f"transformer.h.{index}.attn.attn_dropout"]
            assert stage["calls"] == 1
            assert stage["first_call"]["output"][0]["shape"] == [1, config["n_head"], positions, positions]
    else:
        for index in range(config["num_hidden_layers"]):
            path = f"backbone.layers.{index}.mixer"
            assert stage_map[path]["calls"] == 1 and stage_map[f"{path}.act"]["calls"] == 2
            assert stage_map[path]["first_call"]["output"][0]["shape"] == [1, positions, config["hidden_size"]]
    return {
        "module_calls": calls, "called_module_paths": sum(s["calls"] > 0 for s in stage_map.values()),
        "tensor_summaries_checked": tensor_records, "token_positions": positions,
        "forward_wall_ns": {phase: result["timing"][phase]["wall_ns"] for phase in PHASES},
        "peak_rss_bytes": result["peak_rss_bytes"], "exact_all_logit_parity": True,
    }, links


def verify(args):
    worker = read(args.worker)
    cohort_path = args.cohort / "cohort.json"
    cohort = read(cohort_path)
    assert worker["status"] == "passed" and worker["service_exit"] == worker["worker_exit"] == 0
    assert worker["source_revision"] == cohort["source_revision"]
    assert worker["effective"]["memory.max"] == "16000000000"
    assert worker["effective"]["memory.swap.max"] == "0"
    assert 0 < worker["memory_peak_bytes"] < 16_000_000_000
    assert {"max 0", "oom 0", "oom_kill 0"} <= set(worker["memory_events"])
    assert digest(args.cohort / "sandbox.json") == cohort["sandbox_raw_sha256"]
    assert len(set(cohort["physical_core_logical_siblings"].values())) == 6

    records, links, models = {}, {}, {}
    for arm, checkpoint in (("gpt2", args.gpt2), ("mamba-130m", args.mamba)):
        path = args.cohort / f"{arm}.json"
        trace_sha = digest(path)
        assert trace_sha == cohort["arms"][arm]["sha256"]
        result = read(path)
        assert result["bundle_id"] == arm
        records[arm], links[arm] = verify_arm(result, cohort, checkpoint)
        records[arm]["trace_sha256"] = trace_sha
        records[arm]["model_source_sha256"] = result["runtime"]["model_source_sha256"]
        models[arm] = result

    for phase, intersection in cohort["interval_intersections"].items():
        intervals = [model["timing"][phase] for model in models.values()]
        assert intersection["start_ns"] == max(item["start_ns"] for item in intervals)
        assert intersection["end_ns"] == min(item["end_ns"] for item in intervals)
        assert intersection["overlap_ns"] == intersection["end_ns"] - intersection["start_ns"] > 0
        assert all(item["process_cpu_ns"] > 0 for item in intervals)

    return {
        "source_revision": worker["source_revision"], "status": "measured",
        "terminal_worker_status": worker["status"],
        "terminal_worker": {"filename": args.worker.name, "sha256": digest(args.worker)},
        "cohort": {"filename": cohort_path.name, "sha256": digest(cohort_path)},
        "cgroup": {
            "peak_bytes": worker["memory_peak_bytes"], "limit_bytes": 16_000_000_000,
            "swap_limit_bytes": 0, "oom_kills": 0, "worker_elapsed_seconds": worker["elapsed_seconds"],
        },
        "fixture": cohort["fixture"], "cpu_partitions": cohort["cpu_partitions"],
        "interval_intersections": cohort["interval_intersections"], "models": records,
        "checkpoint_links": links,
        "verification_script_sha256": digest(Path(__file__)),
    }


def main():
    parser = ArgumentParser(description=__doc__)
    for name in ("worker", "cohort", "gpt2", "mamba", "output"):
        parser.add_argument(f"--{name}", type=Path, required=True)
    args = parser.parse_args()
    record = verify(args)
    with args.output.open("x") as file:
        json.dump(record, file, indent=2, sort_keys=True, allow_nan=False)
        file.write("\n")
    args.output.chmod(0o400)


if __name__ == "__main__":
    main()
