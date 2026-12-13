"""Summarize task behavior and link it to frozen specialist checkpoint records."""

from argparse import ArgumentParser
from hashlib import sha256
import json
from math import log
from pathlib import Path
import re

from evidence import ARCHIVE, ATLAS, CAP, NATIVE, REGISTRY, SCORES, WSP, binding, digest, load


ATLAS_MAP = CAP / "map.json"
MODELS = {
    "ncm-xsum": ["xsum", "score-xsum"],
    "ncm-tinystories": ["tinystories"],
    "lewm-pusht": ["pusht", "pusht-encode", "latent-weights", "score-latent-fresh"],
    "cram/graph-coloring": ["cram-graph", "score-structured"],
    "ebr/graph-coloring": ["ebr-graph", "score-structured"],
    "trm/attention-ppbench": ["trm-pencil", "score-structured"],
    "gpt2": ["gpt2", "score-sequence-retry1"],
    "mamba-130m": ["mamba-130m", "score-sequence-retry1"],
    "coconut-prontoqa": ["prontoqa_boolean", "latent-weights", "score-latent-fresh", "score-latent-archived-retry1"],
    "codi-gpt2": ["gsm8k-batch", "gsm8k-first", "latent-weights", "score-latent-fresh",
                 "score-latent-archived", "score-latent-archived-retry1"],
    "qwen-coder-instruct": ["w25-baseline", "w25-target", "w25-sham", "w25-restore",
                            "w25-restored", "score-w25", "score-rust-body-archived",
                            "score-rust-definition-archived"],
    "opendcoder": ["dcoder", "score-coding", "score-coding-archived", "score-rust-body-archived"],
    "editflow-text8": ["editflow"],
}


def rows(path):
    return [json.loads(line) for line in path.read_text().splitlines()]


def sequence(model, historical):
    current_root = NATIVE / "sequence" / model
    identity = load(current_root / "identity.json")
    predictions = current_root / "predictions.jsonl"
    old = ATLAS / f"sequence/{historical}-1/predictions.jsonl"
    header, *cases = rows(predictions)
    prior_header, *prior_cases = rows(old)
    states = ("baseline", "zeroed", "sham", "restored")
    if len(cases) != 4 or header["states"]["baseline"]["sha256"] != header["states"]["restored"]["sha256"]:
        raise ValueError(f"invalid restored state or case count for {model}")
    if identity["predictions_sha256"] != digest(predictions):
        raise ValueError(f"changed predictions for {model}")
    for state in states:
        if header["states"][state]["sha256"] != prior_header["states"][state]["sha256"]:
            raise ValueError(f"changed weight state for {model} {state}")
    metrics = (("prefix_nats", "prefix_bytes"), ("intact_suffix_nats", "suffix_bytes"),
               ("rotated_suffix_nats", "suffix_bytes"))
    results = []
    for current, previous in zip(cases, prior_cases, strict=True):
        for key in ("id", "prefix_sha256", "suffix_sha256", "token_sha256", "prefix_bytes", "suffix_bytes"):
            if current[key] != previous[key]:
                raise ValueError(f"changed case {current['id']} attribute {key}")
        differences = [
            abs(current["scores"][state][metric] - previous["scores"][state][metric]) / (log(2) * current[width])
            for state in states for metric, width in metrics
        ]
        if max(differences) > 1e-6:
            raise ValueError(f"sequence replay exceeded the likelihood tolerance for {model}")
        prefix_width = current["prefix_bytes"] * log(2)
        suffix_width = current["suffix_bytes"] * log(2)
        arm = current["scores"]
        results.append({
            "id": current["id"], "prefix_bytes": current["prefix_bytes"],
            "suffix_bytes": current["suffix_bytes"], "maximum_replay_difference_bpb": max(differences),
            "zero_minus_sham_prefix_bpb": (arm["zeroed"]["prefix_nats"] - arm["sham"]["prefix_nats"]) / prefix_width,
            "rotated_minus_intact_native_suffix_bpb":
                (arm["baseline"]["rotated_suffix_nats"] - arm["baseline"]["intact_suffix_nats"]) / suffix_width,
        })
    return {
        "scope": "fresh native replay of four source-only shard-one projections",
        "identity": binding(current_root / "identity.json"), "predictions": binding(predictions),
        "archived_predictions": binding(old), "input_sha256": identity["input_sha256"],
        "checkpoint_sha256": identity["checkpoint_sha256"]["model.safetensors"],
        "runtime_parameter_count": header["model_parameters"],
        "projection": header["projection"], "projection_shape": header["shape"],
        "projection_states": {
            name: {key: header["states"][name][key] for key in ("sha256", "edit_l2", "changed")}
            for name in states
        },
        "cases": results,
        "archived_full_score": binding(ARCHIVE / "logs/score-sequence-retry1.log"),
    }


def ncm(name):
    current = NATIVE / name
    manifest = load(current / "outputs.json")
    for filename, wanted in manifest.items():
        if digest(current / filename) != wanted:
            raise ValueError(f"changed NCM {name} artifact {filename}")
    report = load(current / "report.json")
    if not report["restored_decoder_replay_exact"]:
        raise ValueError(f"NCM {name} restoration failed")
    arms = {}
    for arm, arm_report in report["arms"].items():
        values = arm_report["rows"]
        arms[arm] = {
            "n": len(values), "raw_ids_changed": sum(item["raw_ids_changed"] for item in values),
            "rendered_outputs_changed": sum(item["decoded_changed"] for item in values),
            "n_with_at_least_quarter_drift": sum(4 * item["raw_ids_changed"] >= item["raw_width"] for item in values),
        }
    result = {"scope": "fresh native replay of original X-27 eight-case cohort",
              "input_binding": binding(current / "inputs.json"), "output_binding": binding(current / "outputs.json"),
              "report": binding(current / "report.json"), "changed_raw_decoder_ids": arms,
              "decoder_restoration_exact": report["restored_decoder_replay_exact"], "edits": report["weights"]}
    score = SCORES / "score-xsum.json"
    if name == "xsum" and score.is_file():
        result["external_overlap_score"] = binding(score)
        result["rouge_l_by_arm"] = {arm: part["mean"]["rougeL"] for arm, part in load(score)["arms"].items()}
        result["archived_factual_support_audit"] = binding(CAP / "grounding/result.md")
    return result


def wsp_tensor(checkpoint, tensor, channel):
    with (checkpoint / "model.safetensors").open("rb") as source:
        count = int.from_bytes(source.read(8), "little")
        if count != 32_280:
            raise ValueError("unexpected WSP safetensors header")
        header = json.loads(source.read(count))
        entry = header[tensor]
        start, end = entry["data_offsets"]
        expected_size = 2 * 896 * 4864
        if entry["dtype"] != "BF16" or entry["shape"] != [896, 4864] or end - start != expected_size:
            raise ValueError("unexpected WSP BF16 matrix")
        source.seek(start + count + 8)
        values = source.read(expected_size)
    if len(values) != expected_size:
        raise ValueError("short WSP matrix")
    column = b"".join(values[i:i + 2] for i in range(2 * channel, len(values), 2 * 4864))
    return {"matrix_sha256": sha256(values).hexdigest(), "column_sha256": sha256(column).hexdigest()}


def w25():
    fit_path = WSP / "fit/fit.json"
    fit = load(fit_path)
    checkpoints = {
        "baseline": REGISTRY / "baselines/qwen-coder-instruct/ea3f2471cf1b1f0db85067f1ef93848e38e88c25",
        "target": REGISTRY / "variants/qwen-coder-instruct/wsp-rust-target-01",
        "sham": REGISTRY / "variants/qwen-coder-instruct/wsp-rust-sham-01",
        "restored": NATIVE / "w25-restored-checkpoint",
    }
    model = {}
    for arm in ("baseline", "target", "sham", "restored"):
        current = NATIVE / f"w25-{arm}"
        receipt_path = current / "receipt.json"
        if not receipt_path.is_file():
            continue
        receipt = load(receipt_path)
        prediction = current / "predictions.jsonl"
        logits = current / "logits.jsonl"
        if digest(prediction) != receipt["predictions_sha256"] or digest(logits) != receipt["logits_sha256"]:
            raise ValueError(f"WSP {arm} output differs from its receipt")
        model[arm] = {
            "checkpoint_sha256": receipt["weight_sha256_rechecked"], "native_output": binding(prediction),
            "candidate_receipt": binding(receipt_path), "logits_sha256": receipt["logits_sha256"],
            "weight": wsp_tensor(checkpoints[arm], fit["tensor"], fit["selected"]["channel"]),
        }
    if "restored" in model:
        for key in ("checkpoint_sha256", "logits_sha256", "weight"):
            if model["restored"][key] != model["baseline"][key]:
                raise ValueError(f"WSP restoration failed {key}")
        if model["restored"]["native_output"]["sha256"] != model["baseline"]["native_output"]["sha256"]:
            raise ValueError("WSP restoration changed selected operators")
    result = {
        "scope": "fresh native replay of the frozen X-25 Exercism operator panel",
        "column": {"tensor": fit["tensor"], "column": fit["selected"]["channel"],
                   "shape": [896, 4864], "dtype": "bfloat16", "edited_words": 895},
        "frozen_match": {"sham_to_target_l2_ratio": fit["realized_sham_to_target_norm_ratio"],
                         "sham_target_cosine": fit["realized_cosine"], "fit": binding(fit_path)},
        "arms": model, "physical_restore": binding(ARCHIVE / "logs/w25-restore.log"),
    }
    independent = ARCHIVE.parent / "custody/wsp-independent.json"
    independent_worker = ARCHIVE.parent / "wsp-independent.worker.json"
    if independent.is_file() and load(independent_worker)["status"] == "passed":
        result["independent_operator_score"] = {
            "artifact": binding(independent), "worker": binding(independent_worker),
            "results": load(independent),
        }
    score = SCORES / "score-w25/scores.json"
    if score.is_file():
        graded = load(score)
        original, targeted, _ = graded["arms"]
        if [model[name]["native_output"]["sha256"] for name in ("baseline", "target", "sham")] != graded["prediction_sha256"]:
            raise ValueError("WSP score uses different candidate outputs")
        result["external_tests"] = binding(score)
        result["native_pass_counts"] = {name: item["pass"] for name, item in
                                        zip(("baseline", "target", "sham"), graded["arms"], strict=True)}
        result["native_cases"] = original["n"]
        result["paired_comparisons"] = graded["comparisons"]
        result["switched_cases"] = [
            {"id": left["id"], "baseline": left["native"], "target": right["native"]}
            for left, right in zip(original["cases"], targeted["cases"], strict=True)
            if left["operator"] != right["operator"]
        ]
    return result


def output_evidence(modules):
    for name, short in (("ncm-xsum", "xsum"), ("ncm-tinystories", "tinystories")):
        if (NATIVE / short / "outputs.json").is_file():
            modules[name]["behavior"] = ncm(short)
    for model, historical in (("gpt2", "gpt2"), ("mamba-130m", "mamba")):
        if (NATIVE / "sequence" / model / "identity.json").is_file():
            modules[model]["behavior"] = sequence(model, historical)
    if (NATIVE / "w25-baseline/receipt.json").is_file():
        modules["qwen-coder-instruct"]["behavior"] = w25()
    independent = ARCHIVE.parent / "custody/native-independent.json"
    worker = ARCHIVE.parent / "native-independent-score.worker.json"
    if independent.is_file() and load(worker)["status"] == "passed":
        verification = load(independent)
        coverage = {"lewm-pusht": "forecast", "cram/graph-coloring": "cram", "ebr/graph-coloring": "ebr"}
        for module, endpoint in coverage.items():
            details = verification[endpoint]
            modules[module]["independent_score"] = {
                "artifact": binding(independent), "worker": binding(worker),
                "results": {key: value for key, value in details.items() if key != "rows"},
            }
    path = SCORES / "score-structured/result.json"
    if path.is_file():
        for record in load(path)["checkpoints"].values():
            model = modules[record["module"]]
            model["behavior"] = {"scope": "fresh native inference on reused X-27 graph or PPBench cases",
                                 "scorer": binding(path), "observed_weight": record["target"],
                                 "scope_breakdown": record["outcome"]}
    for directory, case_count in (("latent-fresh-inputs", 1), ("latent-archived-inputs", 48)):
        path = SCORES / directory / f"scores-codi-{case_count:02}.json"
        if not path.is_file():
            continue
        result = load(path)
        for task, model in (("lewm", "lewm-pusht"), ("coconut", "coconut-prontoqa"), ("codi", "codi-gpt2")):
            modules[model].setdefault("behavior", {})[directory.removesuffix("-inputs")] = {
                "scorer": binding(path), "metrics": result[task],
            }
    path = NATIVE / "editflow/readback.json"
    if path.is_file():
        data = load(path)
        modules["editflow-text8"]["behavior"] = {
            "scope": "fresh native edit proposals and offline exact-edit replay",
            "scorer": binding(path), "scores": data["scores"], "parameters": data["model"]["parameters"],
            "intervention": data["model"]["intervention"],
        }
    for name, scope in (("score-coding", "fresh Open-dCoder and archived Qwen outputs"),
                        ("score-coding-archived", "archived outputs for both models")):
        path = SCORES / name / "result.json"
        if path.is_file():
            data = load(path)
            modules["opendcoder"].setdefault("behavior", {})[name] = {
                "scope": scope, "scorer": binding(path), "metrics": data["opendcoder"],
            }
    for short in ("rust-body", "rust-definition"):
        path = SCORES / f"score-{short}-archived/result.json"
        if path.is_file():
            data = load(path)
            for model, output in data.get("models", {"qwen-coder-instruct": data}).items():
                modules[model].setdefault("behavior", {})[short] = {
                    "scope": "fresh native Rust tests on archived candidate generations",
                    "scorer": binding(path), "n": output["n"], "compiled": output["compiled"],
                    "pass_at_1": output["pass_at_1"],
                }


def official_result(root, base):
    for path in (root / base, *sorted(root.glob(f"{base}-retry*"))):
        if (path / "outputs.json").is_file():
            receipt = ARCHIVE / "workers" / f"{path.name}.json"
            if not receipt.is_file():
                continue
            observation = load(receipt)
            if observation["status"] == "passed":
                return path, observation
    return None, None


def official_models():
    root = ARCHIVE / "official"
    output = {}
    for task in ("wmt14", "lm1b", "lm1b-medium", "lm1b-large"):
        family = "wmt14" if task == "wmt14" else "lm1b"
        control = "guided" if family == "wmt14" else "no-penalties"
        module = f"ncm-{task}" if task != "lm1b" else "ncm-lm1b-small"
        results = {}
        files = {}
        predictions = {}
        attempts = []
        for arm in ("release", control):
            for operation in ("infer", "score"):
                stem = f"official-{operation}-{task}-{arm}"
                for path in sorted((ARCHIVE / "workers").glob(f"{stem}*.json")):
                    if isinstance(load(path).get("service_exit"), int):
                        attempts.append(path.stem)
            candidate, worker = official_result(root, f"official-infer-{task}-{arm}")
            if candidate is None:
                continue
            identity = candidate / "identity.json"
            meta = load(identity)
            files.update({filename: {"sha256": wanted, "bytes": (root / "input" / filename).stat().st_size}
                          for filename, wanted in meta["model_sha256"].items()})
            raw = candidate / "predictions.json"
            raw_binding = binding(raw)
            if load(candidate / "outputs.json")[raw.name] != raw_binding["sha256"]:
                raise ValueError("official NCM output digest mismatch")
            predictions[arm] = load(raw)
            result = {"case_projection": binding(root / f"fixtures/{family}-cases.json"),
                      "release_revision": meta["weights_revision"],
                      "parameters": load(candidate / "model.json"), "candidate_identity": binding(identity),
                      "frozen_predictions": raw_binding,
                      "candidate_worker": candidate.name, "candidate_wall_s": worker["elapsed_seconds"],
                      "candidate_peak_bytes": worker["memory_peak_bytes"]}
            score, worker = official_result(root, f"official-score-{task}-{arm}")
            if score is not None:
                score_identity = load(score / "identity.json")
                if score_identity["inputs_sha256"]["predictions.json"] != raw_binding["sha256"]:
                    raise ValueError("official NCM score uses a different prediction file")
                metric = score / "metrics.json"
                if load(score / "outputs.json")[metric.name] != digest(metric):
                    raise ValueError("official NCM metric digest mismatch")
                result.update({"external_score": load(metric),
                               "external_score_identity": binding(score / "identity.json"),
                               "score_worker": score.name, "score_wall_s": worker["elapsed_seconds"],
                               "score_peak_bytes": worker["memory_peak_bytes"]})
                if score_identity["model_sha256"]:
                    result["scorer_weights"] = {
                        key: {"sha256": value, "bytes": (root / "input" / key).stat().st_size}
                        for key, value in score_identity["model_sha256"].items()
                    }
            results[arm] = result
        if results:
            scope = ("new eight-item official public WMT14 test slice" if task == "wmt14"
                     else "new generation using one draw per official LM1B seed")
            output[module] = {"scope": scope, "files": files, "arms": results, "x29_attempts": attempts}
            if len(predictions) == 2:
                key = "id" if task == "wmt14" else "seed"
                pairs = list(zip(predictions["release"], predictions[control], strict=True))
                if any(base[key] != changed[key] for base, changed in pairs):
                    raise ValueError("official NCM paired inference cases drifted")
                rows = [
                    {key: base[key], "positions": len(base["raw_ids"]),
                     "changed_positions": sum(a != b for a, b in zip(base["raw_ids"], changed["raw_ids"], strict=True)),
                     "text_changed": base["text"] != changed["text"]}
                    for base, changed in pairs
                ]
                output[module]["arm_difference"] = {"compared_to_release": control, "rows": rows}
    return output

def lm1b_display_check(modules):
    root = ARCHIVE / "official"
    vocabulary = root / "input/bert-tokenizer/vocab.txt"
    panels = {}
    for size in ("small", "medium", "large"):
        model = modules.get(f"ncm-lm1b-{size}")
        if model is None or len(model["arms"]) != 2:
            continue
        task = "lm1b" if size == "small" else f"lm1b-{size}"
        config = root / f"input/{task}-config.yaml"
        eos_token, = re.findall(r"^\s*eos_token: '([^']+)'\s*$", config.read_text(), re.MULTILINE)
        eos_id = vocabulary.read_text().splitlines().index(eos_token)
        release, control = (load(ARCHIVE / model["arms"][arm]["frozen_predictions"]["path"])
                            for arm in ("release", "no-penalties"))
        cases = []
        for left, right in zip(release, control, strict=True):
            a, b = left["raw_ids"], right["raw_ids"]
            ends = [ids.index(eos_id) if eos_id in ids else None for ids in (a, b)]
            changed = [i for i, pair in enumerate(zip(a, b, strict=True)) if pair[0] != pair[1]]
            after = sum(all(end is not None and i > end for end in ends) for i in changed)
            cases.append({"seed": left["seed"], "first_eos_index": ends,
                          "empty_display": [not left["text"], not right["text"]],
                          "same_display": left["text"] == right["text"],
                          "changed_raw_positions": len(changed), "changes_after_both_eos": after})
        panels[size] = {"configuration": binding(config), "vocabulary": binding(vocabulary),
                        "eos_token": eos_token, "eos_id": eos_id,
                        "arm_order": ["release", "no-penalties"], "cases": cases}
    return panels


def latent_archive_check():
    worker = ARCHIVE / "workers/gsm8k-first.json"
    if not worker.is_file() or load(worker)["status"] != "passed":
        return None
    fresh = NATIVE / "gsm8k-first.predictions.jsonl"
    archived = ATLAS / "latent/gsm8k-batch-00.predictions.jsonl"
    current, = rows(fresh)
    previous, = (row for row in rows(archived) if row["id"] == current["id"])
    fields = ("answer", "tokens", "interventions")
    arm_matches = {
        arm: {field: current["arms"][arm][field] == previous["arms"][arm][field] for field in fields}
        for arm in ("native", "zero", "shift")
    }
    return {"scope": "one public CODI case", "id": current["id"], "fresh": binding(fresh),
            "archived": binding(archived), "matches": arm_matches}


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    atlas = load(ATLAS_MAP)
    modules = {}
    for row in atlas["modules"]:
        module = row["module"]
        if module not in MODELS:
            continue
        components = {}
        for observation in row["observations"]:
            for tensor in observation["bindings"]:
                if "native_path" in tensor:
                    components[tensor["native_path"]] = tensor
        modules[module] = {
            "releases": row["checkpoints"], "x27_named_tensor_bindings": sorted(components.values(), key=lambda t: t["native_path"]),
            "x29_attempts": MODELS[module],
        }
    if modules.keys() != MODELS.keys():
        raise ValueError("missing model from atlas registry")
    output_evidence(modules)
    modules.update(official_models())
    with args.output.open("x") as target:
        json.dump({"schema": "violet-x29-specialist-modules-v1", "atlas_map": binding(ATLAS_MAP),
                   "modules": modules, "codi_archive_check": latent_archive_check(),
                   "lm1b_native_display_check": lm1b_display_check(modules)},
                  target, indent=2, allow_nan=False)
        target.write("\n")


if __name__ == "__main__":
    main()
