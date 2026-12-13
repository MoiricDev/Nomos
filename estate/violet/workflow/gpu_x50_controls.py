"""Admission and output checks for the pinned X-50 matched controls."""
import json
import os
from pathlib import Path
import re

import gpu_worker as gpu

PROFILE = "x50-blade-controls"
PREDICTION_ARMS = {
    "c0a": "c0a",
    "c0b": "c0b",
    "k1-search": "k1_search",
    "k32": "k32",
    "zero": "zero",
    "wrong-episode": "wrong_episode",
    "wrong-workspace": "wrong_workspace",
    "wrong-titans": "wrong_titans",
}
C0B_ENGINE = Path.home() / "Projects/local-inference/artifacts/engines/mistralrs-v0.9.5/mistralrs"
MAX_WALL_MS = 120_000


def run_id(value):
    return isinstance(value, str) and re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]{0,95}", value)


def hex_digest(value, length=64):
    return isinstance(value, str) and re.fullmatch(rf"[0-9a-f]{{{length}}}", value)


def positive_bounded_integer(value, limit):
    return type(value) is int and 0 < value <= limit


def pinned_path(pin, path):
    if (not isinstance(pin, dict) or set(pin) != {"path", "sha256"}
            or pin["path"] != str(path) or not hex_digest(pin["sha256"])):
        raise ValueError(f"X-50 controls requires a pin for {path.name}")
    return pin["sha256"]


def auxiliary_pins(engine, required, optional=()):
    files = engine.get("auxiliary_files")
    if not isinstance(files, list) or len(files) not in range(len(required), len(required) + len(optional) + 1):
        raise ValueError("invalid X-50 auxiliary model file pins")
    by_path = {str(path): path for path in (*required, *optional)}
    seen = set()
    for pin in files:
        if not isinstance(pin, dict) or not isinstance(pin.get("path"), str):
            raise ValueError("invalid X-50 auxiliary model pin")
        path = by_path.get(pin["path"])
        if path is None or path in seen:
            raise ValueError("unexpected or duplicate X-50 auxiliary model file")
        pinned_path(pin, path)
        seen.add(path)
    if not set(required) <= seen:
        raise ValueError("X-50 model file pins are incomplete")


def verify_manifest(manifest, root):
    if (set(manifest) != {"schema", "revisions", "engines", "c0b_context_tokens", "verifier",
                         "calibration", "candidates", "tokens", "tool_calls", "seed"}
            or manifest["schema"] != "violet-x50-run-v1" or manifest["c0b_context_tokens"] != 4096
            or not isinstance(manifest["revisions"], dict)
            or set(manifest["revisions"]) != {"barb", "metron", "violet"}
            or not all(hex_digest(rev, 40) for rev in manifest["revisions"].values())
            or not isinstance(manifest["engines"], dict)
            or set(manifest["engines"]) != {"c0a", "c0b", "k1_search", "k32"}):
        raise ValueError("invalid X-50 controls run manifest")
    verifier = root / "bin/metron-agent"
    inputs = {
        "verifier": verifier,
        "calibration": root / "calibration-input-v1.json",
        "candidates": root / "candidates-v1.json",
    }
    gpu.x50_pins({key: pinned_path(manifest[key], path) for key, path in inputs.items()}, inputs)

    models = gpu.x50_model_files()
    args = ["--backend", "cuda", "--accelerator", "blade",
            "--modernbert-dir", str(models["modernbert_config"].parent),
            "--qwen-dir", str(models["qwen_config"].parent),
            "--checkpoint", str(models["v5_manifest"].parent)]
    engine_keys = {"binary", "arguments", "weights", "tokenizer", "auxiliary_files"}
    engines = manifest["engines"]
    for arm, engine in engines.items():
        if not isinstance(engine, dict) or set(engine) != engine_keys:
            raise ValueError(f"invalid X-50 controls engine: {arm}")
        if arm == "c0b":
            if engine["arguments"] != []:
                raise ValueError("C0b engine arguments are fixed")
            qwen = gpu.X50_MODELS / "qwen2.5-coder-1.5b-instruct-q4_k_m"
            pinned_path(engine["binary"], C0B_ENGINE)
            pinned_path(engine["weights"], qwen / "qwen2.5-coder-1.5b-instruct-q4_k_m.gguf")
            pinned_path(engine["tokenizer"], qwen / "tokenizer.json")
            auxiliary_pins(engine, (), (qwen / "config.json", qwen / "tokenizer_config.json"))
            continue
        if engine["arguments"] != args:
            raise ValueError("X-50 BARB engine requires its exact reviewed CUDA invocation")
        pinned_path(engine["binary"], root / "bin/barb-infer")
        pinned_path(engine["weights"], models["v5_weights"])
        pinned_path(engine["tokenizer"], models["qwen_tokenizer"])
        auxiliary_pins(engine, tuple(path for key, path in models.items()
                                     if key not in {"v5_weights", "qwen_tokenizer"}))
    if engines["c0a"] != engines["k1_search"] or engines["k1_search"] != engines["k32"]:
        raise ValueError("X-50 BARB arms must have identical pinned artifacts and launch options")


def verify_calibration(result, manifest_sha, cohort_sha):
    if (set(result) != {"schema", "manifest_sha256", "calibration_sha256", "elapsed_us"}
            or result["schema"] != "violet-x50-calibration-v1"
            or result["manifest_sha256"] != manifest_sha or result["calibration_sha256"] != cohort_sha
            or not isinstance(result["elapsed_us"], list) or len(result["elapsed_us"]) != 13
            or any(not positive_bounded_integer(us, MAX_WALL_MS * 1_000)
                   for us in result["elapsed_us"])):
        raise ValueError("X-50 calibration output differs from the pinned calibration envelope")
    samples = sorted(result["elapsed_us"])
    p95 = samples[(95 * len(samples) + 99) // 100 - 1]
    return (p95 + 999) // 1_000


def verify_frozen(record, registration, manifest, manifest_pin, binary, manifest_path, root):
    if (not isinstance(registration, dict)
            or set(registration) != {"sha256", "calibration_run", "worker_sha256"}
            or not run_id(registration["calibration_run"])):
        raise ValueError("X-50 scoring requires a committed frozen plan and calibration worker")
    frozen_path = root / "controls-frozen-v1.json"
    calibration_root = root / "controls" / registration["calibration_run"]
    worker_path = calibration_root / "worker.json"
    gpu.x50_pins({"frozen": registration["sha256"], "worker": registration["worker_sha256"]},
                 {"frozen": frozen_path, "worker": worker_path})

    worker = gpu.x50_read_json(worker_path, 256 * 1024)
    info = worker.get("gpu")
    calibration_path = calibration_root / "calibration.json"
    expected_command = [str(binary), "x50", "calibrate", "--manifest", str(manifest_path),
                        "--out", str(calibration_path)]
    if (not isinstance(info, dict) or worker.get("status") != "passed" or worker.get("mode") != "gpu"
            or worker.get("worker_exit") != 0 or worker.get("command") != expected_command
            or worker.get("physical_cores") != 4 or worker.get("hard_mib") != record["hard_mib"]
            or any(worker.get(key) != record.get(key) for key in
                   ("kernel", "policy_sha256", "runner_sha256", "cpu_placement"))
            or info.get("profile") != PROFILE or info.get("x50_stage") != "calibrate"
            or any(info.get(key) != record["gpu"].get(key) for key in
                   ("uuid", "driver", "nvrtc_sha256", "toolkit_version"))
            or not hex_digest(info.get("gate_sha256"))
            or info.get("x50_manifest_sha256") != manifest_pin
            or info.get("x50_output") != str(calibration_path)
            or info.get("x50_candidate_exit") != 0 or info.get("final_bytes") != 0
            or info.get("x50_swap_peak_bytes") != 0
            or not positive_bounded_integer(info.get("x50_dmem_peak_bytes"), 3072 * gpu.MIB)
            or not positive_bounded_integer(info.get("x50_child_rss_peak_bound_bytes"), 3584 * gpu.MIB)):
        raise ValueError("X-50 lacks a matching successful calibration worker receipt")
    calibration_pin = info.get("x50_output_sha256")
    gpu.x50_pins({"calibration": calibration_pin}, {"calibration": calibration_path})
    cohort_pin = manifest["calibration"]["sha256"]
    wall_ms = verify_calibration(gpu.x50_read_json(calibration_path, 64 * 1024), manifest_pin, cohort_pin)
    frozen = gpu.x50_read_json(frozen_path, 64 * 1024)
    if (set(frozen) != {"schema", "manifest_sha256", "calibration_sha256", "candidates_sha256", "wall_ms"}
            or frozen["schema"] != "violet-x50-freeze-v1" or frozen["manifest_sha256"] != manifest_pin
            or frozen["calibration_sha256"] != calibration_pin
            or frozen["candidates_sha256"] != manifest["candidates"]["sha256"]
            or type(frozen["wall_ms"]) is not int or frozen["wall_ms"] != wall_ms):
        raise ValueError("X-50 frozen plan does not match its measured calibration p95 or candidate inputs")
    return frozen_path, frozen, calibration_path


def row_keys_pin(keys):
    return gpu.sha256(json.dumps(keys, separators=(",", ":"), ensure_ascii=False).encode()).hexdigest()


def prediction_keys(cohort_path, arm):
    cohort = gpu.x50_read_json(cohort_path, 16 * gpu.MIB)
    return [
        (episode["id"], index)
        for episode in cohort["episodes"]
        if ("wrong-" not in arm or episode.get("wrong_episode") is not None)
        for index in range(len(episode["turns"]))
    ]


def admit(record, manifest):
    raw = gpu.reviewed_bytes(manifest)
    profile = json.loads(raw)
    if not isinstance(profile, dict):
        raise ValueError("invalid X-50 controls GPU registration")
    toolkit = Path(record["toolkit"]).resolve(strict=True)
    if toolkit != gpu.DEFAULT_TOOLKIT.resolve(strict=True):
        raise ValueError("X-50 controls requires the qualified Blade CUDA SDK")
    components = ("lib64/libnvrtc.so", "nvvm/libdevice/libdevice.10.bc")
    if any(gpu.digest(toolkit / rel) != gpu.digest(gpu.X50_TOOLKIT / rel) for rel in components):
        raise ValueError("X-50 controls CUDA_PATH differs from the qualified SDK")
    if record.get("hard_mib") != 3584 or record.get("physical_cores") != 4:
        raise ValueError("X-50 controls requires the 3,584 MiB X-00 GPU envelope and four physical CPU cores")

    root = gpu.X50_RUN_ROOT
    if profile.get("schema") == "violet-x50-blade-translator-v1":
        admit_translator(record, raw, profile, root)
        return
    if (set(profile) != {"schema", "runner_sha256", "manifest_sha256", "libdevice_sha256", "frozen"}
            or profile["schema"] != "violet-x50-blade-controls-v1"):
        raise ValueError("invalid X-50 controls GPU registration")
    binary = root / "bin/leonardo-flywheel"
    manifest_path = root / "controls-manifest-v1.json"
    args = record["command"]
    if len(args) < 7 or args[:2] != [str(binary), "x50"] or args[3:5] != ["--manifest", str(manifest_path)]:
        raise ValueError("X-50 controls requires the exact registered invocation")
    stage = args[2]
    output = Path(args[-1])
    name = output.parent.name
    output_name = "calibration.json" if stage == "calibrate" else "predictions.json"
    if (not run_id(name) or output != root / "controls" / name / output_name
            or output.resolve() != output or output.exists() or output.is_symlink()):
        raise ValueError("X-50 controls requires a fresh registered output path")

    gpu.x50_pins({key: profile[f"{key}_sha256"] for key in ("runner", "manifest", "libdevice")},
                 {"runner": binary, "manifest": manifest_path,
                  "libdevice": gpu.X50_TOOLKIT / "nvvm/libdevice/libdevice.10.bc"})
    if not os.access(binary, os.X_OK):
        raise ValueError("X-50 controls runner must be executable")
    config = gpu.x50_read_json(manifest_path, gpu.MIB)
    verify_manifest(config, root)
    info = dict(profile=PROFILE, x50_stage=stage, x50_output=str(output),
                x50_manifest_sha256=profile["manifest_sha256"], candidate_sha256=profile["runner_sha256"],
                x50_calibration_cohort_sha256=config["calibration"]["sha256"],
                x50_candidate_cohort_sha256=config["candidates"]["sha256"],
                x50_registration_sha256=gpu.sha256(raw).hexdigest(),
                x50_source_revisions=config["revisions"], x50_cuda_path=str(gpu.X50_TOOLKIT))

    if stage == "calibrate" and args[5:] == ["--out", str(output)]:
        if profile["frozen"] is not None:
            raise ValueError("X-50 controls registration is already frozen")
    elif stage == "run" and len(args) == 13 and args[9] == "--arm" and args[10] in PREDICTION_ARMS:
        path, frozen, calibration_path = verify_frozen(
            record, profile["frozen"], config, profile["manifest_sha256"], binary, manifest_path, root,
        )
        pin = profile["frozen"]["sha256"]
        arm = args[10]
        if args[5:] != ["--frozen", str(path), "--expected-sha", pin, "--arm", arm, "--out", str(output)]:
            raise ValueError("X-50 scoring requires the exact committed frozen plan and SHA")
        keys = prediction_keys(Path(config["candidates"]["path"]), arm)
        info.update(x50_arm=PREDICTION_ARMS[arm], x50_frozen_sha256=pin, x50_wall_ms=frozen["wall_ms"],
                    x50_calibration_path=str(calibration_path), x50_calibration_sha256=frozen["calibration_sha256"],
                    x50_calibration_worker_sha256=profile["frozen"]["worker_sha256"],
                    x50_prediction_keys_sha256=row_keys_pin(keys))
    else:
        raise ValueError("X-50 controls requires the exact registered invocation")
    record["gpu"].update(info)


def verify_output(info):
    path = Path(info["x50_output"])
    if path.resolve(strict=True) != path:
        raise ValueError("X-50 controls output path changed")
    result = gpu.x50_read_json(path, 16 * gpu.MIB)
    info["x50_output_sha256"] = gpu.digest(path)
    manifest = info["x50_manifest_sha256"]
    if info["x50_stage"] == "calibrate":
        info["x50_warm_p95_ms"] = verify_calibration(result, manifest, info["x50_calibration_cohort_sha256"])
        return
    expected_schema = ("violet-x50-translator-predictions-v1" if info["x50_stage"] == "translator-run"
                       else "violet-x50-predictions-v1")
    if (set(result) != {"schema", "arm", "frozen_sha256", "manifest_sha256", "candidates_sha256", "rows"}
            or result["schema"] != expected_schema or result["arm"] != info["x50_arm"]
            or result["manifest_sha256"] != manifest or result["frozen_sha256"] != info["x50_frozen_sha256"]
            or result["candidates_sha256"] != info["x50_candidate_cohort_sha256"]
            or not isinstance(result["rows"], list) or not result["rows"]
            or any(not isinstance(row, dict) or not isinstance(row.get("episode"), str)
                   or type(row.get("turn")) is not int or "error" not in row or "response" not in row
                   or (row["error"] is None) == (row["response"] is None)
                   for row in result["rows"])):
        raise ValueError("X-50 candidate outputs do not match the frozen prediction envelope")
    keys = [(row["episode"], row["turn"]) for row in result["rows"]]
    if row_keys_pin(keys) != info["x50_prediction_keys_sha256"]:
        raise ValueError("X-50 scoring output omits, duplicates, or reorders pinned candidate turns")
    info["x50_prediction_rows"] = len(result["rows"])
    info["x50_prediction_failures"] = sum(row["error"] is not None for row in result["rows"])

TRANSLATOR_ARMS = {
    "t1": "t1",
    "t1-wrong-episode": "t1_wrong_episode",
    "t1-zero": "t1_zero",
    "t2": "t2",
    "t2-wrong-episode": "t2_wrong_episode",
    "t2-zero": "t2_zero",
}
OPENDCODER = Path("/data/violet/public-models/baselines/opendcoder/d0d86d5b99960c05258bb1f8265dd91564dbac67")
OPENDCODER_PINS = {
    "weights": "59c1a005f4b672bdd3bbdab6258b283dff3b87bab5cc4bbc0d479e8388f77b6e",
    "tokenizer": "4f3ead5ffbb2abfb9e51757b104af5174f59c994ff3b2ca715d344dc66ee1f4e",
    "config": "fcd627396dda21d8f93425a6c18f1be20cd6bfe219f5e939fd33ba8357d7a1d9",
    "generation_config": "c269052c80cbb710726e30ad35c24172486bd1be17c64681a2230cafc5057119",
}


def verify_phase_zero(path, frozen, root):
    phase = gpu.x50_read_json(path, gpu.MIB)
    required = {"controls_scoring", "session_memory", "trajectory_custody", "verification_rendering"}
    digests = {"train_shard_sha256", "custody_receipt_sha256", "probe_sha256"}
    if (set(phase) != {"schema", "gates", "qualified_phase0"} | digests
            or phase["schema"] != "violet-x50-phase0-launch-v1"
            or not isinstance(phase["gates"], dict) or set(phase["gates"]) != required
            or not all(hex_digest(phase[key]) for key in digests)):
        raise ValueError("X-50 translator requires all four Phase 0 launch gates")
    for name, pin in phase["gates"].items():
        if not isinstance(pin, dict) or not isinstance(pin.get("path"), str) or not Path(pin["path"]).is_absolute():
            raise ValueError("X-50 phase gate requires an absolute artifact pin")
        gate_path = Path(pin["path"])
        gpu.x50_pins({name: pinned_path(pin, gate_path)}, {name: gate_path})
        gate = gpu.x50_read_json(gate_path, gpu.MIB)
        if (set(gate) != {"schema", "gate", "passed", "evidence"}
                or gate["schema"] != "violet-x50-phase0-gate-v1" or gate["gate"] != name
                or gate["passed"] is not True or not isinstance(gate["evidence"], list) or not gate["evidence"]):
            raise ValueError(f"X-50 translator has an unqualified Phase 0 gate: {name}")
        if name == "controls_scoring" and frozen not in gate["evidence"]:
            raise ValueError("X-50 Phase 0 matched controls use a different frozen budget")

    local_path = root / "verification/phase0-qualified.json"
    gpu.x50_pins({"qualified_phase0": pinned_path(phase["qualified_phase0"], local_path)},
                 {"qualified_phase0": local_path})
    qualified = gpu.x50_read_json(local_path, gpu.MIB)
    if (qualified.get("schema") != "violet-x50-phase0-local-v1" or qualified.get("status") != "qualified"
            or qualified.get("cu_spent") != 0
            or qualified.get("controls", {}).get("frozen_sha256") != frozen["sha256"]):
        raise ValueError("X-50 translator requires successful matching local Phase 0 qualification")


def verify_translator(config, arm, stage_root, root, manifest, base):
    keys = {"schema", "arm", "stage", "revisions", "phase0_receipt", "base_manifest", "frozen", "rubric_sha256",
            "binary", "adapter", "checkpoint_manifest", "donor"}
    if (set(config) != keys or config["schema"] != "violet-x50-translator-v1"
            or config["arm"] not in ("t1", "t2")
            or not (arm == config["arm"] or arm.startswith(config["arm"] + "-"))
            or config["stage"] not in ("pilot", "full", "extension")
            or not hex_digest(config["rubric_sha256"])):
        raise ValueError("invalid X-50 translator registration")
    revisions = config["revisions"]
    if (not isinstance(revisions, dict) or set(revisions) != {"barb", "metron", "violet"}
            or not all(hex_digest(revision, 40) for revision in revisions.values())
            or revisions["metron"] != base["revisions"]["metron"]):
        raise ValueError("X-50 translator must pin source revisions and reuse the Phase 0 verifier")
    files = {
        "phase0_receipt": root / "verification/phase0-launch.json",
        "base_manifest": root / "controls-manifest-v1.json",
        "frozen": root / "controls-frozen-v1.json",
        "binary": root / "bin/barb-infer-launch",
        "adapter": stage_root / "adapters.safetensors",
        "checkpoint_manifest": stage_root / "manifest.json",
    }
    pins = {name: pinned_path(config[name], path) for name, path in files.items()}
    gpu.x50_pins(pins, files)
    if pins["base_manifest"] != manifest["base_manifest_sha256"] or pins["frozen"] != manifest["frozen"]["sha256"]:
        raise ValueError("X-50 translator cannot replace the frozen Phase 0 manifest or budget")
    verify_phase_zero(files["phase0_receipt"], config["frozen"], root)
    if not os.access(files["binary"], os.X_OK):
        raise ValueError("X-50 translator BARB renderer must be executable")
    checkpoint = gpu.x50_read_json(files["checkpoint_manifest"], gpu.MIB)
    if (checkpoint.get("schema") != "barb.x50.adapter-checkpoint.v1"
            or checkpoint.get("arm") != config["arm"]
            or checkpoint.get("adapters_sha256") != pins["adapter"]
            or checkpoint.get("brain_sha256") != base["engines"]["k32"]["weights"]["sha256"]
            or type(checkpoint.get("global_step")) is not int or checkpoint["global_step"] <= 0):
        raise ValueError("X-50 checkpoint manifest does not bind to translator adapter")

    k32 = base["engines"]["k32"]
    qwen = Path(k32["tokenizer"]["path"]).parent
    donor_root = qwen if config["arm"] == "t1" else OPENDCODER
    donor_files = {
        "weights": donor_root / "model.safetensors",
        "tokenizer": donor_root / "tokenizer.json",
        "config": donor_root / "config.json",
        "generation_config": donor_root / "generation_config.json",
    }
    if not isinstance(config["donor"], dict) or set(config["donor"]) != set(donor_files):
        raise ValueError("X-50 translator donor requires weights, tokenizer, model config, and generation config pins")
    donor_pins = {name: pinned_path(config["donor"][name], path) for name, path in donor_files.items()}
    if config["arm"] == "t1":
        k32_files = {pin["path"]: pin["sha256"] for pin in [k32["tokenizer"], *k32["auxiliary_files"]]}
        expected = {name: k32_files.get(str(path)) for name, path in donor_files.items()}
    else:
        expected = OPENDCODER_PINS
    if (checkpoint.get("donor_sha256") != donor_pins["weights"]
            or checkpoint.get("donor_tokenizer_sha256") != donor_pins["tokenizer"]):
        raise ValueError("X-50 checkpoint was trained with a different translator donor")
    if donor_pins != expected:
        raise ValueError("X-50 translator donor differs from the pinned donor edition")
    gpu.x50_pins(donor_pins, donor_files)
    # The translator reuses the K32 brain and its ModernBERT/tokenizer projection.
    # The two donor decoders are pinned separately above.
    brain_pins = [k32["weights"], k32["tokenizer"], *k32["auxiliary_files"]]
    records = {str(pin["path"]): Path(pin["path"]) for pin in brain_pins}
    gpu.x50_pins({pin["path"]: pin["sha256"] for pin in brain_pins}, records)
    return pins


def admit_translator(record, raw, profile, root):
    if (set(profile) != {"schema", "runner_sha256", "base_manifest_sha256", "libdevice_sha256",
                        "frozen", "registration_sha256"}
            or not isinstance(profile["frozen"], dict)):
        raise ValueError("invalid X-50 translator GPU registration")
    binary = root / "bin/leonardo-flywheel-launch"
    base_path = root / "controls-manifest-v1.json"
    args = record["command"]
    if (len(args) != 11 or args[:4] != [str(binary), "x50", "translator-run", "--registration"]
            or args[5:7] != ["--registration-sha", profile["registration_sha256"]]
            or args[7] != "--arm" or args[8] not in TRANSLATOR_ARMS or args[9] != "--out"):
        raise ValueError("X-50 translator requires the exact registered invocation")
    registration = Path(args[4])
    stage_root = registration.parent
    output = Path(args[10])
    if (not run_id(stage_root.name) or registration != root / "translators" / stage_root.name / "registration.json"
            or not run_id(output.parent.name) or output != stage_root / "runs" / output.parent.name / "predictions.json"
            or output.resolve() != output or output.exists() or output.is_symlink()):
        raise ValueError("X-50 translator requires a registered checkpoint and fresh output path")
    gpu.x50_pins(
        dict(runner=profile["runner_sha256"], base=profile["base_manifest_sha256"],
             registration=profile["registration_sha256"], libdevice=profile["libdevice_sha256"]),
        dict(runner=binary, base=base_path, registration=registration,
             libdevice=gpu.X50_TOOLKIT / "nvvm/libdevice/libdevice.10.bc"),
    )
    if not os.access(binary, os.X_OK):
        raise ValueError("X-50 translator runner must be executable")
    base = gpu.x50_read_json(base_path, gpu.MIB)
    verify_manifest(base, root)
    _, frozen, calibration = verify_frozen(
        record, profile["frozen"], base, profile["base_manifest_sha256"],
        root / "bin/leonardo-flywheel", base_path, root,
    )
    config = gpu.x50_read_json(registration, gpu.MIB)
    arm = args[8]
    pins = verify_translator(config, arm, stage_root, root, profile, base)
    keys = prediction_keys(Path(base["candidates"]["path"]), arm)
    record["gpu"].update(
        profile=PROFILE, x50_stage="translator-run", x50_output=str(output),
        x50_manifest_sha256=profile["registration_sha256"], candidate_sha256=profile["runner_sha256"],
        x50_calibration_cohort_sha256=base["calibration"]["sha256"],
        x50_candidate_cohort_sha256=base["candidates"]["sha256"],
        x50_registration_sha256=gpu.sha256(raw).hexdigest(),
        x50_phase0_receipt_sha256=pins["phase0_receipt"],
        x50_checkpoint_sha256=pins["checkpoint_manifest"],
        x50_adapter_sha256=pins["adapter"],
        x50_source_revisions=config["revisions"], x50_base_source_revisions=base["revisions"],
        x50_cuda_path=str(gpu.X50_TOOLKIT),
        x50_arm=TRANSLATOR_ARMS[arm], x50_frozen_sha256=profile["frozen"]["sha256"],
        x50_wall_ms=frozen["wall_ms"], x50_calibration_path=str(calibration),
        x50_calibration_sha256=frozen["calibration_sha256"],
        x50_calibration_worker_sha256=profile["frozen"]["worker_sha256"],
        x50_prediction_keys_sha256=row_keys_pin(keys),
    )
