#!/usr/bin/env python3
"""Measure released NCM weights with paired, sandboxed native inference."""

import argparse
from contextlib import contextmanager
import hashlib
import json
from pathlib import Path
import resource
import subprocess
import sys
import time
from unittest.mock import patch


MODELS = ("xsum", "tinystories", "sudoku")
KINDS = {"xsum": ("summary", "text"), "tinystories": ("story", "text"),
         "sudoku": ("sudoku_solution", "cells")}
CODEC_TARGET = "decoder.middle_block.mlp.c_proj.weight"


def file_sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def write_json(path, data):
    with path.open("x", encoding="utf-8") as stream:
        json.dump(data, stream, ensure_ascii=False, indent=2, allow_nan=False)
        stream.write("\n")


def launch():
    root = Path(__file__).resolve().parents[3]
    sys.path.insert(0, str(root / "experiments/intelligence-modules/ncm"))
    from sandbox import DEFAULT_REGISTRY, DEFAULT_RUNTIME, GPT2_REVISION, NCM_REVISION
    from sandbox import PUBLIC_REVISION, WEIGHTS, isolated_command

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("model", choices=MODELS)
    parser.add_argument("cases", type=Path)
    parser.add_argument("output_directory", type=Path)
    parser.add_argument("--registry", type=Path, default=DEFAULT_REGISTRY)
    parser.add_argument("--runtime", type=Path, default=DEFAULT_RUNTIME)
    parser.add_argument("--timeout", type=int, default=240)
    args = parser.parse_args()
    args.threads = 4

    bundle, variant = WEIGHTS[args.model]
    source = args.registry / "implementations/HazyResearch/ncm" / NCM_REVISION
    assert subprocess.check_output(["git", "-C", source, "rev-parse", "HEAD"],
                                   text=True).strip() == NCM_REVISION
    subprocess.run(["git", "-C", source, "diff", "--exit-code", "HEAD", "--",
                    "models", "tokenization", "utils", "config/eval", "scripts/eval_shard.py"],
                   check=True)
    checkpoint = args.registry / "baselines" / bundle / PUBLIC_REVISION
    catalog = json.loads((root / "experiments/public-models/catalog.json").read_text())
    entry = next(entry for entry in catalog["bundles"] if entry["id"] == bundle)
    assert entry["revision"] == PUBLIC_REVISION
    import_record = json.loads((checkpoint / "violet-import.json").read_text())
    digests = {"bundle_id": bundle, "checkpoint_revision": PUBLIC_REVISION,
               "upstream_revision": NCM_REVISION, "checkpoint_files": {}}
    for entry in entry["files"]:
        key = entry["path"]
        if key.startswith(variant + "/") and not key.endswith("README.md"):
            expected = entry.get("sha256", import_record["sha256"][key])
            observed = file_sha(checkpoint / key)
            assert observed == expected, key
            digests["checkpoint_files"][key] = observed
    if args.model == "xsum":
        path = args.registry / "baselines/gpt2" / GPT2_REVISION
        record = json.loads((path / "violet-import.json").read_text())
        digests["gpt2_revision"] = GPT2_REVISION
        digests["gpt2_files"] = {}
        for name in ("config.json", "merges.txt", "tokenizer.json", "tokenizer_config.json", "vocab.json"):
            observed = file_sha(path / name)
            assert observed == record["sha256"][name], name
            digests["gpt2_files"][name] = observed
    digests["case_sha256"] = file_sha(args.cases)
    digests["protocol_sha256"] = file_sha(Path(__file__).with_name("protocol.md"))
    digests["script_sha256"] = file_sha(Path(__file__))
    command = isolated_command(args, measurement=(Path(__file__).resolve(), []))
    write_json(args.output_directory / "inputs.json", digests)
    code = subprocess.run(command, env={}, stdin=subprocess.DEVNULL).returncode
    if code == 0:
        write_json(args.output_directory / "outputs.json", {
            path.name: file_sha(path) for path in sorted(args.output_directory.glob("*"))
            if path.is_file()
        })
    return code


@contextmanager
def perturb(torch, weight, checkpoint, name):
    from observe import tensor_digest

    original = weight.detach().clone()
    direction = original.roll(shifts=1, dims=1) - original
    norm = torch.linalg.vector_norm(original)
    shift = 0.25 * norm / torch.linalg.vector_norm(direction)
    try:
        weight.copy_(original + shift * direction)
        record = {
            "checkpoint": checkpoint, "storage_key": f"model/{name}",
            "shape": list(weight.shape), "dtype": str(weight.dtype),
            "elements": weight.numel(), "bytes": weight.numel() * weight.element_size(),
            "changed_elements": int(torch.count_nonzero(weight - original)),
            "before_sha256": tensor_digest(original), "perturbed_sha256": tensor_digest(weight),
            "original_l2": float(norm), "delta_l2": float(torch.linalg.vector_norm(weight - original)),
        }
        record["relative_delta_l2"] = record["delta_l2"] / record["original_l2"]
        assert abs(record["relative_delta_l2"] - 0.25) < 1e-5
        yield record
    finally:
        weight.copy_(original)
    record["restored_sha256"] = tensor_digest(weight)
    assert record["before_sha256"] == record["restored_sha256"]


def generate(ncm, model, cases, batch_size):
    original = ncm.model.generate
    batches = []

    def capture(*args, **kwargs):
        codes = original(*args, **kwargs)
        batches.append(codes.clone())
        return codes

    started = time.perf_counter()
    with patch.object(ncm.model, "generate", capture):
        predictions, trace = ncm.predict(model, cases, batch_size)
    seconds = time.perf_counter() - started
    if model == "tinystories":
        assert len(batches) == len(cases) and all(len(batch) == 1 for batch in batches)
    else:
        assert len(batches) == 1 and len(batches[0]) == len(cases)
    return {"predictions": predictions, "trace": trace, "code_batches": batches,
            "seconds": seconds}


def decode(ncm, model, cases, batches, latents):
    kind, field = KINDS[model]
    started = time.perf_counter()
    ids = []
    for latent in latents:
        logits = ncm.codec.vqvae.decoder(latent)
        tokens = ncm.summary_tokens(logits) if model == "xsum" else logits.argmax(-1)
        ids.extend(tokens.tolist())
    predictions = []
    trace = []
    for (key, _), tokens in zip(cases, ids, strict=True):
        decoded = ncm.decode(tokens)
        trace.append({"id": key, "raw_ids": tokens, "decoded": decoded})
        value = decoded.replace("|", "") if model == "sudoku" else decoded
        predictions.append({"id": key, "prediction": {"kind": kind, field: value}})
    return {"predictions": predictions, "trace": trace, "code_batches": batches,
            "seconds": time.perf_counter() - started}


def reconstruct(torch, vq, codes, retained_indices):
    z = torch.zeros(codes.shape[0], vq.levels[-1], vq.embed_dim, dtype=torch.float32)
    result = {}
    for level, indices in enumerate(codes.split(list(vq.levels), dim=1)):
        z, _ = vq.get_next_autoregressive_input(level, z, vq.embeddings[level](indices))
        if level in retained_indices:
            result[level] = z.clone()
    # The independent traversal must match native reconstruction at full width.
    _, levels = vq.idx_to_zhats(codes, return_zlevels=True)
    assert torch.equal(result[len(vq.levels) - 1], levels[-1])
    return result


def diffs(first, second):
    assert len(first) == len(second)
    changes = [index for index, (a, b) in enumerate(zip(first, second, strict=True)) if a != b]
    return len(changes), changes[0] if changes else None


def report_rows(torch, ncm, model, levels, native, arm):
    from observe import tensor_digest

    baseline = torch.cat(native["code_batches"], dim=0)
    changed = torch.cat(arm["code_batches"], dim=0)
    baseline_codes = baseline.split(levels, dim=1)
    changed_codes = changed.split(levels, dim=1)
    code_gaps = [torch.ne(a, b).sum(1).tolist() for a, b in zip(baseline_codes, changed_codes, strict=True)]
    rows = []
    for index, (before, after) in enumerate(zip(native["trace"], arm["trace"], strict=True)):
        assert before["id"] == after["id"]
        drift, first_diff = diffs(before["raw_ids"], after["raw_ids"])
        level_drift = [gap[index] for gap in code_gaps]
        first_level = next((level for level, count in enumerate(level_drift) if count), None)
        visible = [token for token in after["raw_ids"] if token not in (ncm.eos, ncm.pad)]
        if ncm.conf.generation.get("cut_at_eos", True) and ncm.eos in after["raw_ids"]:
            visible = [token for token in after["raw_ids"][:after["raw_ids"].index(ncm.eos)] if token != ncm.pad]
        rows.append({
            "id": before["id"], "changed_positions_by_level": level_drift,
            "first_changed_level": first_level, "codes_sha256": tensor_digest(changed[index]),
            "raw_ids_changed": drift, "first_raw_id_change": first_diff, "raw_width": len(after["raw_ids"]),
            "decoded_changed": before["decoded"] != after["decoded"],
            "visible_token_count": len(visible),
            "rendered_characters": len(arm["predictions"][index]["prediction"][KINDS[model][1]]),
        })
    return rows


def measure():
    sys.path.insert(0, "/app")
    from predict import add_model_arguments, load_model, read_cases, validate_model_arguments, write_jsonl
    import torch

    parser = argparse.ArgumentParser(description=__doc__)
    add_model_arguments(parser)
    args = parser.parse_args(sys.argv[2:])
    validate_model_arguments(parser, args)
    assert args.threads == 4
    cases = read_cases(args.cases, args.model)
    assert len(cases) == 8
    started = time.perf_counter()
    torch.manual_seed(0)
    ncm = load_model(args)
    initialized = time.perf_counter() - started
    net = ncm.model
    codec = ncm.codec.vqvae
    vq = codec.vq
    levels = list(vq.levels)
    batch_size = 1 if args.model == "tinystories" else 8
    arms = {}
    records = {}
    with torch.inference_mode():
        arms["native"] = native = generate(ncm, args.model, cases, batch_size)
        suffix = "weight" if args.model == "sudoku" else "proj.weight"
        for arm, index in (("first-head", 0), ("last-head", len(net.lm_heads) - 1)):
            target = f"lm_heads.{index}.{suffix}"
            with perturb(torch, net.get_parameter(target), "generator.pt", target) as record:
                arms[arm] = generate(ncm, args.model, cases, batch_size)
            records[arm] = record

        retained = {"first-scale": 0, "mid-scale": len(levels) // 2, "penultimate-scale": len(levels) - 2}
        batches = native["code_batches"]
        final = len(levels) - 1
        reconstructed = [reconstruct(torch, vq, codes, set(retained.values()) | {final}) for codes in batches]
        final_latents = [result[final] for result in reconstructed]
        with perturb(torch, codec.get_parameter(CODEC_TARGET), "tokenizer.pt", CODEC_TARGET) as record:
            arms["decoder"] = decode(ncm, args.model, cases, batches, final_latents)
        records["decoder"] = record
        arms["restored-decoder"] = control = decode(ncm, args.model, cases, batches, final_latents)
        assert control["predictions"] == native["predictions"]
        assert [row["raw_ids"] for row in control["trace"]] == [row["raw_ids"] for row in native["trace"]]
        for arm, level in retained.items():
            arms[arm] = decode(ncm, args.model, cases, batches, [result[level] for result in reconstructed])

    metrics = {}
    for arm, value in arms.items():
        rows = report_rows(torch, ncm, args.model, levels, native, value)
        lower_bound = net._lvl_first if arm == "first-head" else final
        if arm in ("first-head", "last-head"):
            assert all(sum(row["changed_positions_by_level"][:lower_bound]) == 0 for row in rows)
        else:
            assert all(row["first_changed_level"] is None for row in rows)
        predictions_path = Path("/outputs") / f"{arm}.predictions.jsonl"
        trace_path = Path("/outputs") / f"{arm}.trace.jsonl"
        write_jsonl(predictions_path, value["predictions"])
        write_jsonl(trace_path, value["trace"])
        code_rows = torch.cat(value["code_batches"]).tolist()
        write_jsonl(Path("/outputs") / f"{arm}.codes.jsonl",
                    ({"id": row["id"], "codes_by_level": [full[sum(levels[:i]):sum(levels[:i + 1])]
                      for i in range(len(levels))]}
                     for row, full in zip(rows, code_rows, strict=True)))
        metrics[arm] = {"seconds": value["seconds"], "rows": rows}
    write_json(Path("/outputs/report.json"), {
        "model": args.model, "torch": torch.__version__, "scale_widths": levels,
        "first_learned_scale": net._lvl_first, "retained_partial_level": retained,
        "batch_size": batch_size, "threads": args.threads, "initialize_seconds": initialized,
        "peak_rss_bytes": resource.getrusage(resource.RUSAGE_SELF).ru_maxrss * 1024,
        "generator_head_policy": "codebook-distance" if net.config.tie_heads_to_codebook else "linear",
        "initial_codes": "learned-query" if net.query_level0 else "released-unigram",
        "restored_decoder_replay_exact": True, "weights": records, "arms": metrics,
    })
    return 0


if __name__ == "__main__":
    raise SystemExit(measure() if sys.argv[1:2] == ["measure"] else launch())
