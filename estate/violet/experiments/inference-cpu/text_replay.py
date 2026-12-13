"""Check the frozen XSum likelihood comparison without importing candidate code."""

from argparse import ArgumentParser
from hashlib import sha256
import json
import math
from pathlib import Path
from subprocess import check_output


SOURCE_HASH = "dc7f9ff80ae930ac0efb834a01683848a2ecddbbcb12376a5b4f2dd6bc3ca90a"
PROTOCOL = {
    "git_commit": "4a34c062df9c642d9c10bbd2010dcb10c6ad91b4",
    "sha256": "ad8ae0577b97365cdc3d809a32a38379460c4202fdcfc29d539cd7dcb3cb69e5",
}
IDS = ["38264402", "39070183", "38899892", "39339718"]
TIERS = [128, 512, 2048]
PLANS = {"gpt2": (1, 4, 4, 1), "mamba-130m": (4, 1, 1, 4)}
CHECKPOINTS = {
    "gpt2": ("607a30d783dfa663caf39e06633721c8d4cfcd7e",
             "248dfc3911869ec493c76e65bf2fcf7f615828b0254c12b473182f0f81d3a707",
             "85f9d6e6b106f4fbba9baec0fd2898033f22fb09193a6ecd8164e798f1d5fa64"),
    "mamba-130m": ("1e76775f628fbf1350fbe4dbb3d971ba64af25a1",
                   "1a5ed29c492ef4d485df3b7c2c8109771696589855b2162ad1ba618b6067cbea",
                   "e42f67d860580fa291f2ca997011878fd100a9262432e51113e4ea4de7df4778"),
}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(raw):
    return sha256(raw).hexdigest()


def records(raw):
    return [json.loads(line) for line in raw.splitlines()]


def prefixes(row):
    raw = row["case"]["text"].encode()
    lengths = {}
    for limit in TIERS:
        end = min(limit, len(raw))
        while end < len(raw) and raw[end] & 0xc0 == 0x80:
            end -= 1
        lengths[limit] = end
    return lengths


def scores(predictions, source):
    require([row["id"] for row in predictions] == IDS, "reordered or incomplete predictions")
    indexed = {}
    for index, (article, prediction) in enumerate(zip(source, predictions, strict=True)):
        profile = prediction["prediction"]
        require(set(prediction) == {"id", "prediction"} and
                set(profile) == {"kind", "measurements"} and
                profile["kind"] == "text_likelihood_profile", "changed prediction schema")
        measurements = profile["measurements"]
        require([score["byte_limit"] for score in measurements] == TIERS, "reordered or missing tier")
        lengths = prefixes(article)
        for score in measurements:
            tier = score["byte_limit"]
            require(set(score) == {"byte_limit", "bytes", "tokens", "nll_nats", "forward_ns"},
                    "changed measurement schema")
            require(score["bytes"] == lengths[tier], "UTF-8 denominator mismatch")
            require(type(score["tokens"]) is int and 1 <= score["tokens"] <= 1024, "invalid tokens")
            require(math.isfinite(score["nll_nats"]) and score["nll_nats"] > 0, "invalid NLL")
            require(type(score["forward_ns"]) is int and score["forward_ns"] > 0, "invalid wall time")
            indexed[tier, index] = score
    return indexed


def agreement(baseline, other):
    require(baseline.keys() == other.keys(), "different cases or tier keys")
    deltas = {}
    for key, expected in baseline.items():
        actual = other[key]
        require((actual["bytes"], actual["tokens"]) == (expected["bytes"], expected["tokens"]),
                f"different denominator for tier {key[0]}, case {IDS[key[1]]}")
        delta = abs(actual["nll_nats"] - expected["nll_nats"])
        require(delta <= max(0.001, 0.000002 * expected["nll_nats"]),
                f"NLL mismatch for tier {key[0]}, case {IDS[key[1]]}: {delta}")
        deltas[key] = delta
    return {str(tier): max(deltas[tier, index] for index in range(len(IDS))) for tier in TIERS}


def summarize_calls(identity, indexed, width):
    tiers = {}
    matched = set()
    for tier in TIERS:
        calls = [call for call in identity["forward_calls"] if call["byte_limit"] == tier]
        padded, shapes = 0, []
        for call in calls:
            start, count, positions = (call[k] for k in ("first_case_index", "rows", "positions"))
            require(0 <= start < len(IDS) and 1 <= count <= width and start + count <= len(IDS),
                    "invalid call span")
            require(start // width == (start + count - 1) // width, "crossed input window")
            keys = {(tier, index) for index in range(start, start + count)}
            require(not matched.intersection(keys), "case or tier scored in multiple model calls")
            matched.update(keys)
            actual = [indexed[key]["tokens"] for key in keys]
            require(positions == max(actual) and count * positions <= 4096, "incorrect call shape")
            require(4 * count * positions <= 5 * sum(actual), "excess padding")
            require(type(call["wall_ns"]) is int and call["wall_ns"] > 0 and
                    type(call["process_cpu_ns"]) is int and call["process_cpu_ns"] > 0,
                    "invalid or missing call timing")
            require(all(indexed[key]["forward_ns"] == call["wall_ns"] for key in keys),
                    "prediction wall time disagrees with its model call")
            shapes.append([count, positions])
            padded += count * positions
        if width > 1:
            require(any(count > 1 for count, _ in shapes), "unexercised batch tier")
        measurements = [indexed[tier, index] for index in range(len(IDS))]
        byte_count = sum(m["bytes"] for m in measurements)
        tokens = sum(m["tokens"] for m in measurements)
        tiers[str(tier)] = {
            "utf8_bytes": byte_count, "tokens": tokens, "padding_positions": padded - tokens,
            "bits_per_byte": math.fsum(m["nll_nats"] for m in measurements) / math.log(2) / byte_count,
            "token_lengths": [m["tokens"] for m in measurements], "forward_shapes": shapes,
            "forward_wall_ns": sum(call["wall_ns"] for call in calls),
            "forward_process_cpu_ns": sum(call["process_cpu_ns"] for call in calls),
        }
    require(matched == indexed.keys() and all(c["byte_limit"] in TIERS for c in identity["forward_calls"]),
            "timing scopes failed to partition the complete denominator")
    return tiers


def frozen_pass(directory, model, width, selected, historical, candidate):
    identity_raw = (directory / "identity.json").read_bytes()
    identity = json.loads(identity_raw)
    worker_path = directory.with_suffix(".worker.json")
    worker_raw = worker_path.read_bytes()
    worker = json.loads(worker_raw)
    require(worker["status"] == "passed" and worker["worker_exit"] == worker["service_exit"] == 0,
            f"failed worker: {directory}")
    require(worker["source_revision"] == identity["git_commit"] == candidate, "unbound source revision")
    require(identity["source_records_sha256"] == SOURCE_HASH, "unbound public fixture")
    require(identity["checkpoint_revision"] == CHECKPOINTS[model][0] and
            identity["checkpoint_sha256"]["model.safetensors"] == CHECKPOINTS[model][1],
            "wrong checkpoint")
    require(identity["arm"] == model and identity["runtime"]["batch"] == width,
            "worker mislabeled configuration")
    runtime = identity["runtime_readback"]
    require(runtime["threads"] == 6 and runtime["inter_op_threads"] == 1 and
            identity["runtime"]["precision"] == "FP32" and identity["runtime"]["use_cache"] is False and
            len(runtime["cpu_affinity"]) == worker["effective"]["available_cpus"],
            "unexpected runtime or CPU allocation")
    projected_raw = (directory / "input.jsonl").read_bytes()
    predictions_raw = (directory / "predictions.jsonl").read_bytes()
    require(digest(projected_raw) == identity["input_sha256"] and records(projected_raw) == selected,
            "projection disagrees with audited selection")
    require(digest(predictions_raw) == identity["predictions_sha256"], "prediction freeze mismatch")
    indexed = scores(records(predictions_raw), selected)
    if width == 1:
        agreement(historical, indexed)
    tiers = summarize_calls(identity, indexed, width)
    wall = sum(tier["forward_wall_ns"] for tier in tiers.values())
    cpu = sum(tier["forward_process_cpu_ns"] for tier in tiers.values())
    byte_count = sum(tier["utf8_bytes"] for tier in tiers.values())
    sandbox_wall = identity["sandbox_total_wall_ns_including_load"]
    peak = worker["memory_peak_bytes"]
    require(0 < wall <= sandbox_wall <= 60_000_000_000 and 0 < peak <= 16_000_000_000,
            "invalid sandbox/worker resource measurement")
    return indexed, identity, worker, {
        "name": directory.name, "batch_size": width,
        "worker_elapsed_seconds": worker["elapsed_seconds"], "worker_memory_peak_bytes": peak,
        "forward_wall_ns": wall, "forward_process_cpu_ns": cpu, "average_forward_logical_cpus": cpu / wall,
        "scored_utf8_bytes": byte_count,
        "bits_per_byte": math.fsum(m["nll_nats"] for m in indexed.values()) / math.log(2) / byte_count,
        "forward_utf8_bytes_per_second": byte_count * 1e9 / wall,
        "sandbox_wall_ns_including_load": sandbox_wall,
        "input_sha256": identity["input_sha256"], "predictions_sha256": identity["predictions_sha256"],
        "identity_sha256": digest(identity_raw), "worker_sha256": digest(worker_raw), "tiers": tiers,
    }


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("module_survey", type=Path)
    parser.add_argument("candidate_revision")
    args = parser.parse_args()
    raw = (args.module_survey / "public/xsum-16.jsonl").read_bytes()
    require(digest(raw) == SOURCE_HASH, "changed XSum fixture")
    selected = [row for row in records(raw) if len(row["case"]["text"].encode()) >= 2048][:4]
    require([row["id"] for row in selected] == IDS, "unexpected published article order")
    result = {"protocol": PROTOCOL, "candidate_git_commit": args.candidate_revision,
              "evaluator_sha256": digest(Path(__file__).read_bytes()),
              "source_sha256": SOURCE_HASH, "case_ids": IDS, "models": {}}
    for model, order in PLANS.items():
        historical_raw = (args.module_survey / "other" / model / "predictions.jsonl").read_bytes()
        require(digest(historical_raw) == CHECKPOINTS[model][2], "changed archived singleton outputs")
        historical = scores([row for row in records(historical_raw) if row["id"] in IDS], selected)
        passes, measurements, identities, workers = [], [], [], []
        for ordinal, width in enumerate(order, 1):
            directory = args.archive / f"text-{model}-{ordinal}-b{width}"
            indexed, identity, worker, summary = frozen_pass(
                directory, model, width, selected, historical, args.candidate_revision,
            )
            passes.append(summary)
            measurements.append(indexed)
            identities.append(identity)
            workers.append(worker)
        for first, following in zip(workers, workers[1:]):
            require(first["finished_at"] <= following["started_at"], "worker order differs from protocol")
        require(sum(w["elapsed_seconds"] for w in workers) <= 240, "worker budget exceeded")
        for key in ("effective", "kernel", "policy_sha256", "runner_sha256"):
            require(all(worker[key] == workers[0][key] for worker in workers), f"unmatched worker {key}")
        for key in ("checkpoint_sha256", "runtime_readback", "entrypoint_sha256", "runner_sha256",
                    "python_binary_sha256", "python_package_lock_sha256", "sandbox_sha256", "input_sha256"):
            require(all(identity[key] == identities[0][key] for identity in identities),
                    f"unmatched {key} across {model} passes")
        pairs = []
        for start in (0, 2):
            singleton, batch = sorted(range(start, start + 2), key=lambda i: order[i])
            base, opt = passes[singleton], passes[batch]
            pairs.append({
                "single": base["name"], "batch": opt["name"],
                "checked_case_tier_scores": len(measurements[singleton]),
                "max_nll_abs_difference_by_tier": agreement(measurements[singleton], measurements[batch]),
                "forward_throughput_ratio": base["forward_wall_ns"] / opt["forward_wall_ns"],
                "sandbox_speedup_including_load": (base["sandbox_wall_ns_including_load"] /
                                                    opt["sandbox_wall_ns_including_load"]),
            })
        ratios = [pair["forward_throughput_ratio"] for pair in pairs]
        result["models"][model] = {
            "historical_predictions_sha256": CHECKPOINTS[model][2],
            "runtime": identities[0]["runtime_readback"],
            "checkpoint_sha256": identities[0]["checkpoint_sha256"],
            "worker": {"effective_limits": workers[0]["effective"], "kernel": workers[0]["kernel"],
                       "policy_sha256": workers[0]["policy_sha256"], "launcher_sha256": workers[0]["runner_sha256"]},
            "source_hashes": {key: value for key, value in identities[0].items() if key.endswith("_sha256")
                              and isinstance(value, str) and key != "predictions_sha256"},
            "checkpoint_revision": CHECKPOINTS[model][0],
            "passes": passes, "pairs": pairs,
            "forward_outcome": "gain" if min(ratios) > 1 else "regression" if max(ratios) < 1 else "mixed",
        }
    cpuinfo = Path("/proc/cpuinfo").read_text().splitlines()
    cpu_model = next(line.split(":", 1)[1].strip() for line in cpuinfo if line.startswith("model name"))
    topology = check_output(["lscpu", "--parse=CPU,CORE,SOCKET"], text=True, timeout=5)
    result["host"] = {"cpu_model": cpu_model, "cpu_core_socket": [
        [int(value) for value in row.split(",")] for row in topology.splitlines() if not row.startswith("#")
    ]}
    print(json.dumps(result, indent=2, sort_keys=True, allow_nan=False))


if __name__ == "__main__":
    main()
