#!/usr/bin/env python3
"""Run the qualified CUDA vision method on one sealed X-31 film projection."""

import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import subprocess
import sys
from time import monotonic


HERE = Path(__file__).resolve().parent
SLOTS = {"mit": "publisher", "kurzgesagt": "creator", "3blue1brown": "creator", "veritasium": "creator"}
TEMPORAL_SLOT = "nextgqa-temporal"
TEMPORAL_ROOT = Path("/data/violet/x30-nextgqa-intake/temporal-v1")
TEMPORAL_SOURCE_ID = "nextgqa-6413546609"
TEMPORAL_SOURCE_SHA256 = "04a8a40fca7b7aee55b84324e3c4bcfbf84ce2dc7a154b87e95e1412cfb72a6b"
TEMPORAL_CLOCK_MS = 47000
DIRECTED_SLOT = "nextgqa-directed"
DIRECTED_ROOT = Path("/data/violet/x30-nextgqa-intake/directed-v1")
DIRECTED_MODES = (("generic", 8, 4), ("targeted", 24, 12), ("direct", 24, 12))
DIRECTED_REQUEST_COUNT = 56
DIRECTED_SANDBOX_FLAG = "--directed"
DIRECTED_STDIN_BYTES = 8192
MAX_DIRECTED_PROMPT_BYTES = 1600
GROUP_SIZE = 4
TRIAL_METHOD = "split"
METHOD = "split_vision"
BATCH_SIZE = 2
PILOT_CANDIDATE_SHA256 = "29d2ffd52f7a31b494d0c225483b7f27db0f65d47f0888bb82ed89b2b1381b84"
HEX = re.compile(r"[0-9a-f]{64}")
ROW_ID = re.compile(r"w[0-9]{4}")
MAX_PREDICTION_BYTES = 1024 * 1024
CONTACT_HEADER = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x02\x00\x00\x00\x02\x00"


def need(valid, message):
    if not valid:
        raise ValueError(message)


def real_file(path, limit):
    need(path.resolve(strict=True) == path and path.is_file(), f"expected a sealed file: {path.name}")
    with path.open("rb") as stream:
        raw = stream.read(limit + 1)
    need(len(raw) <= limit, f"sealed file exceeds its bound: {path.name}")
    return raw


def approved_file(path, expected, limit):
    raw = real_file(path, limit)
    need(isinstance(expected, str) and HEX.fullmatch(expected) and sha256(raw).hexdigest() == expected,
         f"sealed file differs from its registration: {path.name}")
    return raw


def check_worker_env():
    uuid = os.environ.get("VIOLET_GPU_UUID", "")
    need(re.fullmatch(r"GPU-[0-9a-fA-F-]{36}", uuid)
         and os.environ.get("CUDA_VISIBLE_DEVICES") == uuid
         and os.environ.get("VIOLET_GPU_HARD_MIB") == "3584",
         "film vision requires the qualified workstation GPU worker")
    return uuid


def verify_review(pilot, wire, vision_path):
    config_raw = real_file(HERE / "film.json", 16 * 1024)
    config = json.loads(config_raw)
    need(set(config) == {"winning_method", "batch_size", "pilot_comparison_sha256",
                         "pilot_profile_sha256", "source_roster_sha256"}
         and config["winning_method"] == TRIAL_METHOD
         and type(config["batch_size"]) is int and config["batch_size"] == BATCH_SIZE,
         "film policy needs the reviewed split-vision batch configuration")
    profile = json.loads(approved_file(HERE / "pilot.json", config["pilot_profile_sha256"], 128 * 1024))
    comparison = json.loads(approved_file(pilot.ARCHIVE / "comparison.json",
                                         config["pilot_comparison_sha256"], 128 * 1024))
    expected = [row for row in comparison["cuda"] if (row["method"], row["batch"]) == (TRIAL_METHOD, BATCH_SIZE)]
    need(profile["study"] == "X-31" and profile["input_sha256"] == pilot.INPUT_SHA256
         and comparison["scope"] == "first eight NOAA development windows" and len(expected) == 1,
         "the comparison does not identify the reviewed vision pilot")
    selected = expected[0]
    need(selected["qualified_speedup"] is True and selected["exact_equal"] is True
         and selected["delivered"] == comparison["cpu"]["delivered"] == 8
         and selected["exit_codes"] == comparison["cpu"]["exit_codes"] == [0, 0]
         and 0 < selected["peak_cuda_reserved_bytes"] <= comparison["gpu_limit_bytes"] == 3584 * 1024 * 1024
         and 0 < comparison["sampled_gpu_peak_bytes"] <= comparison["gpu_limit_bytes"]
         and comparison["gpu_final_bytes"] == 0, "film method did not qualify on the sealed pilot")
    approved_file(vision_path, PILOT_CANDIDATE_SHA256, 32 * 1024)
    source_path = HERE.parent / "publisher" / "sources.json"
    sources = json.loads(approved_file(source_path, config["source_roster_sha256"], 128 * 1024))
    mounts, environment, actual = pilot.profile("cuda")
    need(actual == profile["cuda"], "film runtime differs from the qualified pilot profile")
    provenance = {
        "film_config_sha256": sha256(config_raw).hexdigest(), "method": METHOD, "batch_size": BATCH_SIZE,
        "runtime_sha256": sha256(wire(actual)).hexdigest(), "checkpoint": actual["checkpoint"],
        "candidate_sha256": PILOT_CANDIDATE_SHA256, "pilot_qualification": selected,
        **{key: config[key] for key in ("pilot_comparison_sha256", "pilot_profile_sha256", "source_roster_sha256")},
    }
    return sources, mounts, environment, provenance


def read_project(attempt, slot, source, wire, window_ms, prompt):
    def listed(relative, limit):
        record = terminal["files"][relative]
        raw = approved_file(attempt / relative, record["sha256"], limit)
        need(type(record["bytes"]) is int and len(raw) == record["bytes"],
             f"project terminal size differs: {relative}")
        return raw

    terminal_raw = real_file(attempt / "terminal.json", 2 * 1024 * 1024)
    terminal = json.loads(terminal_raw)
    need(terminal["attempt"] == attempt.name and terminal["status"] == "passed"
         and type(terminal["command_exit"]) is int and terminal["command_exit"] == 0,
         "film projection did not produce a passing terminal")
    raw_projection = listed("evidence/projection/manifest.json", 2 * 1024 * 1024)
    projection = json.loads(raw_projection)
    duration = source["duration_ms"]
    need(projection["intake_only"] is True and projection["synthetic"] is False
         and (projection["episode"], projection["media_sha256"], projection["duration_ms"])
         == (source["video_id"], source["sha256"], duration),
         "film projection differs from the registered X-31 source")
    windows = projection["windows"]
    periods = [(lo, min(lo + window_ms, duration)) for lo in range(0, duration, window_ms)]
    need([(row["start_ms"], row["end_ms"], row["id"]) for row in windows]
         == [(lo, hi, f"w{i:04d}") for i, (lo, hi) in enumerate(periods)],
         "film projection differs from its chronological window roster")

    rows, inputs, visuals = [], [], []
    for window in windows:
        if window["status"] != "ready":
            continue
        name, contact = window["id"], window["contact"]
        need(contact["file"] == "contact.png", f"unexpected contact filename for {name}")
        relative = f"{name}/contact.png"
        project_file = f"evidence/projection/{relative}"
        sealed = terminal["files"][project_file]
        need((sealed["sha256"], sealed["bytes"]) == (contact["sha256"], contact["bytes"]),
             f"contact differs between projection and terminal: {name}")
        raw = listed(project_file, 2 * 1024 * 1024)
        need(raw.startswith(CONTACT_HEADER),
             f"film contact must be a 512-by-512 PNG: {name}")
        mount = f"/inputs/{name}.png"
        rows.append({"id": name, "file": relative, "sha256": contact["sha256"]})
        inputs.append({"id": name, "file": mount, "sha256": contact["sha256"], "prompt": prompt})
        visuals.append((attempt / project_file, mount))

    provenance = {"source_id": slot, "source_sha256": source["sha256"],
                  "projection_sha256": sha256(raw_projection).hexdigest()}
    request = {"schema": "x31-publisher-vision-request-v1", **provenance, "prompt": prompt, "rows": rows}
    raw_request = listed("evidence/vision-request.json", 2 * 1024 * 1024)
    need(rows and raw_request == wire(request), "sealed vision request differs from its contact roster")
    provenance.update(request_sha256=sha256(raw_request).hexdigest(),
                      projection_terminal_sha256=sha256(terminal_raw).hexdigest(),
                      ordered_ids=[row["id"] for row in rows])
    return inputs, visuals, provenance


def read_temporal_project(wire, prompt):
    directory = TEMPORAL_ROOT / "projection"
    raw_projection = real_file(directory / "manifest.json", 128 * 1024)
    projection = json.loads(raw_projection)
    need(projection["schema"] == "violet-nextgqa-temporal-contact-v1"
         and projection["source_id"] == TEMPORAL_SOURCE_ID
         and projection["source_media_sha256"] == TEMPORAL_SOURCE_SHA256
         and type(projection["source_clock_ms"]) is int and projection["source_clock_ms"] == TEMPORAL_CLOCK_MS
         and projection["prompt"] == prompt, "temporal projection differs from the registered development input")
    multiscale = sorted({(lo, min(lo + width, TEMPORAL_CLOCK_MS))
                         for width in (4000, 16000) for lo in range(0, TEMPORAL_CLOCK_MS, width)})
    periods = [("coarse", 0, 30000), ("coarse", 30000, TEMPORAL_CLOCK_MS)]
    periods.extend(("multiscale", lo, hi) for lo, hi in multiscale)
    rows = projection["rows"]
    need(isinstance(rows, list) and len(rows) == len(periods), "temporal contact roster is incomplete")

    inputs, visuals = [], []
    for index, (row, (arm, lo, hi)) in enumerate(zip(rows, periods)):
        name = f"w{index:04d}"
        filename = f"{name}.png"
        need((row["id"], row["arm"], row["start_ms"], row["end_ms"], row["file"])
             == (name, arm, lo, hi, filename)
             and type(row["start_ms"]) is int and type(row["end_ms"]) is int,
             f"unexpected temporal contact identity: {name}")
        samples = row["sample_ms"]
        need(isinstance(samples, list) and len(samples) == 4
             and all(type(sample) is int and lo <= sample < hi for sample in samples),
             f"temporal contact samples must be within the interval: {name}")
        path = directory / filename
        raw = approved_file(path, row["sha256"], 2 * 1024 * 1024)
        need(type(row["bytes"]) is int and len(raw) == row["bytes"] and raw.startswith(CONTACT_HEADER),
             f"temporal contact must be a sealed 512-by-512 PNG: {name}")
        mount = f"/inputs/{filename}"
        inputs.append({"id": name, "file": mount, "sha256": row["sha256"], "prompt": prompt})
        visuals.append((path, mount))

    provenance = {"experiment": "x30-nextgqa-temporal-v1", "source_id": TEMPORAL_SOURCE_ID,
                  "source_sha256": TEMPORAL_SOURCE_SHA256, "source_clock_ms": TEMPORAL_CLOCK_MS,
                  "projection_path": str(directory), "output_path": str(TEMPORAL_ROOT / "gpu"),
                  "projection_sha256": sha256(raw_projection).hexdigest(),
                  "request_sha256": sha256(wire(inputs)).hexdigest(), "ordered_ids": [row["id"] for row in inputs]}
    return inputs, visuals, provenance


def directed_prompt(prompt):
    return isinstance(prompt, str) and bool(prompt.strip()) and len(prompt.encode()) <= MAX_DIRECTED_PROMPT_BYTES


def read_directed_project(wire):
    registration_raw = approved_file(
        HERE / f"{DIRECTED_SLOT}.json", os.environ.get("VIOLET_DIRECTED_REGISTRATION_SHA256"), 16 * 1024)
    registration = json.loads(registration_raw)
    directory = DIRECTED_ROOT / "projection"
    raw_projection = approved_file(directory / "manifest.json", registration["projection_sha256"], 256 * 1024)
    projection = json.loads(raw_projection)
    need(isinstance(projection, dict) and set(projection) == {"schema", "cohort_sha256", "rows"}
         and projection["schema"] == "violet-nextgqa-directed-vision-v1"
         and isinstance(projection["cohort_sha256"], str) and HEX.fullmatch(projection["cohort_sha256"]),
         "invalid directed vision projection")
    rows = projection["rows"]
    fields = {"id", "mode", "source_id", "case_id", "window_id", "start_ms", "end_ms",
              "sample_ms", "file", "sha256", "bytes", "prompt"}
    need(isinstance(rows, list) and len(rows) == registration["request_count"] == DIRECTED_REQUEST_COUNT
         and all(isinstance(row, dict) and row.keys() == fields for row in rows),
         "directed vision request roster is incomplete")
    sources = [rows[0]["source_id"], rows[4]["source_id"]]
    need(all(isinstance(source, str) and re.fullmatch(r"[0-9]{1,32}", source) for source in sources)
         and len(set(sources)) == 2, "directed vision requires two distinct source IDs")

    inputs, visuals, contacts, cases = [], [], [], {}
    offset = 0
    for mode, count, per_source in DIRECTED_MODES:
        for position, row in enumerate(rows[offset:offset + count]):
            name = f"w{offset + position:04d}"
            source_no, source_position = divmod(position, per_source)
            case_no, window_no = divmod(source_position, 4)
            contact_no = source_no * 4 + window_no
            filename = f"c{contact_no:04d}.png"
            need((row["id"], row["mode"], row["source_id"], row["window_id"], row["file"])
                 == (name, mode, sources[source_no], f"c{window_no}", filename),
                 f"invalid directed vision identity: {name}")
            lo, hi, samples = row["start_ms"], row["end_ms"], row["sample_ms"]
            need(type(lo) is int and type(hi) is int and 0 <= lo < hi
                 and isinstance(samples, list) and len(samples) == 4
                 and all(type(sample) is int and lo <= sample < hi for sample in samples)
                 and samples == sorted(samples), f"invalid directed vision interval or samples: {name}")
            need(type(row["bytes"]) is int and directed_prompt(row["prompt"]),
                 f"invalid directed vision size or prompt: {name}")
            path = directory / filename
            contact = (lo, hi, samples, row["bytes"], row["sha256"])
            case_id = row["case_id"]
            if mode == "generic":
                need(case_id is None and lo == (contacts[-1][1] if window_no else 0),
                     f"noncontiguous directed vision windows: {name}")
                raw = approved_file(path, row["sha256"], 2 * 1024 * 1024)
                need(len(raw) == row["bytes"] and raw.startswith(CONTACT_HEADER),
                     f"directed vision contact must be a sealed 512-by-512 PNG: {name}")
                contacts.append(contact)
            else:
                need(contact == contacts[contact_no] and isinstance(case_id, str) and HEX.fullmatch(case_id),
                     f"directed vision case or contact differs: {name}")
                case_key = (source_no, case_no)
                if mode == "targeted" and window_no == 0:
                    need(case_id not in cases.values(), f"duplicate directed vision case: {name}")
                    cases[case_key] = case_id
                need(cases[case_key] == case_id, f"directed vision case order differs: {name}")
            mount = f"/inputs/{name}.png"
            inputs.append({"id": name, "file": mount, "sha256": row["sha256"], "prompt": row["prompt"]})
            visuals.append((path, mount))
        offset += count

    need(all(len(wire(inputs[start:start + GROUP_SIZE])) <= DIRECTED_STDIN_BYTES
             for start in range(0, len(inputs), GROUP_SIZE)), "directed vision group exceeds its wire bound")
    provenance = {
        "experiment": "x30-nextgqa-directed-v1", "cohort_sha256": projection["cohort_sha256"],
        "projection_path": str(directory), "output_path": str(DIRECTED_ROOT / "gpu"),
        "projection_sha256": sha256(raw_projection).hexdigest(),
        "registration_sha256": sha256(registration_raw).hexdigest(),
        "request_sha256": sha256(wire(inputs)).hexdigest(), "ordered_ids": [row["id"] for row in inputs],
    }
    return inputs, visuals, provenance


def sandbox_main():
    import vision

    args = sys.argv[1:]
    directed = args == [DIRECTED_SANDBOX_FLAG]
    need(not args or directed, "unexpected film sandbox invocation")
    limit = DIRECTED_STDIN_BYTES if directed else 4096
    raw = sys.stdin.buffer.read(limit + 1)
    need(len(raw) <= limit, "film sandbox request exceeds its bound")
    rows = json.loads(raw)
    need(isinstance(rows, list) and 1 <= len(rows) <= GROUP_SIZE, "expected one bounded film group")
    ids = [row["id"] for row in rows]
    need(all(ROW_ID.fullmatch(name) for name in ids) and ids == sorted(set(ids)), "invalid film group order")
    for row in rows:
        prompt_ok = directed_prompt(row["prompt"]) if directed else row["prompt"] == vision.PROMPT
        need(row["file"] == f"/inputs/{row['id']}.png" and prompt_ok
             and HEX.fullmatch(row["sha256"]), "invalid film sandbox row")
    decisions, timing, memory = vision.infer(rows, "cuda", BATCH_SIZE, split_vision=True)
    for row in decisions:
        row.update(device="cuda", method=METHOD, batch_size=BATCH_SIZE, timing=timing, memory=memory)
        print(json.dumps(row, sort_keys=True, ensure_ascii=False, allow_nan=False), flush=True)


def check_group(inference, request, predictions):
    inference.check_prediction(request, predictions, "vision")
    for row in predictions:
        tokens = row["generated_token_ids"]
        need(row["method"] == METHOD and row["device"] == "cuda"
             and type(row["batch_size"]) is int and row["batch_size"] == BATCH_SIZE
             and isinstance(tokens, list) and 0 < len(tokens) <= 40
             and all(type(token) is int and token >= 0 for token in tokens)
             and isinstance(row["text"], str) and len(row["text"].encode()) <= 2000
             and isinstance(row["timing"], dict)
             and 0 < row["memory"]["peak_cuda_allocated_bytes"] <= row["memory"]["peak_cuda_reserved_bytes"]
             <= 3584 * 1024 * 1024, f"invalid film CUDA result: {row['id']}")


def run_slot(slot):
    sys.path.insert(0, str(HERE))
    import pilot
    from pilot import inference
    from media import WINDOW_MS, digest, seal, wire

    uuid = check_worker_env()
    vision_path = HERE / "vision.py"
    sources, mounts, environment, reviewed = verify_review(pilot, wire, vision_path)
    if slot == DIRECTED_SLOT:
        inputs, visuals, projected = read_directed_project(wire)
        output = DIRECTED_ROOT / "gpu"
        need(output.resolve() == output, "directed vision output must use the fixed directory")
        output.mkdir(mode=0o700, exist_ok=True)
        need(not any(output.iterdir()), "directed vision output must be empty")
        receipt_schema = "x30-nextgqa-directed-vision-receipt-v1"
    elif slot == TEMPORAL_SLOT:
        inputs, visuals, projected = read_temporal_project(wire, inference.VISION_PROMPT)
        output = TEMPORAL_ROOT / "gpu"
        need(output.resolve() == output, "temporal vision output must use the fixed directory")
        output.mkdir(mode=0o700, exist_ok=True)
        need(not any(output.iterdir()), "temporal vision output must be empty")
        receipt_schema = "x30-nextgqa-temporal-vision-receipt-v1"
    else:
        attempts = pilot.ARCHIVE.parent / "attempts"
        prefix = f"x31-{SLOTS[slot]}-{slot}"
        project = attempts / f"{prefix}-project-01"
        inputs, visuals, projected = read_project(project, slot, sources[slot], wire, WINDOW_MS, inference.VISION_PROMPT)
        evidence = attempts / f"{prefix}-vision-01" / "evidence"
        need(evidence.resolve(strict=True) == evidence and evidence.is_dir(),
             "the film lifecycle must reserve its vision attempt before launch")
        output = evidence / "vision"
        output.mkdir(mode=0o700)
        receipt_schema = "x31-publisher-vision-receipt-v1"

    environment["CUDA_VISIBLE_DEVICES"] = uuid
    files = [(source, target) for target, source in mounts.items()
             if target.removeprefix("/lib64/") not in inference.OFFLINE.RUNTIME_LIBS]
    files += [(vision_path, "/candidate/vision.py"), (Path(__file__).resolve(), "/candidate/film.py")]
    command = ["/runtime/python/bin/python3.12", "-B", "-s", "/candidate/film.py"]
    if slot == DIRECTED_SLOT:
        command.append(DIRECTED_SANDBOX_FLAG)
    devices = ["--dev-bind", "/dev/urandom", "/dev/urandom", "--proc", "/proc"]
    for device in pilot.DEVICES:
        devices += ["--dev-bind", device, device]

    all_rows, timings = [], []
    for offset in range(0, len(inputs), GROUP_SIZE):
        request = inputs[offset:offset + GROUP_SIZE]
        argv = inference.OFFLINE.sandbox_argv(command, files + visuals[offset:offset + GROUP_SIZE],
                                              environment=inference.ENV | environment, dev_null=True)
        argv[1:1] = devices
        stdout = output / f"batch-{offset:04d}.stdout"
        stderr = output / f"batch-{offset:04d}.stderr"
        started = monotonic()
        try:
            with stdout.open("xb") as out, stderr.open("xb") as err:
                subprocess.run(argv, input=wire(request), env={}, stdout=out, stderr=err, timeout=360, check=True)
        finally:
            for path in (stdout, stderr):
                if path.exists():
                    path.chmod(0o400)
        predictions = [json.loads(line) for line in real_file(stdout, MAX_PREDICTION_BYTES).splitlines()]
        check_group(inference, request, predictions)
        all_rows.extend(predictions)
        timings.append({"offset": offset, "rows": len(predictions), "seconds": monotonic() - started,
                        "stdout_sha256": digest(stdout), "stderr_sha256": digest(stderr)})

    payload = b"".join(map(wire, all_rows))
    need(len(payload) <= 8 * MAX_PREDICTION_BYTES, "film predictions exceed the archive bound")
    seal(output / "predictions.jsonl", payload)
    receipt = {"schema": receipt_schema, **reviewed, **projected,
               "requested": len(inputs), "admitted": len(all_rows), "batches": timings,
               "evaluation_passes_per_group": ["cold", "warm"],
               "film_program_sha256": digest(Path(__file__).resolve()), "predictions_sha256": sha256(payload).hexdigest()}
    seal(output / "receipt.json", wire(receipt))
    print(wire({"requested": len(inputs), "admitted": len(all_rows),
                "receipt_sha256": digest(output / "receipt.json")}).decode(), end="")


def main():
    os.umask(0o077)
    if HERE == Path("/candidate"):
        sandbox_main()
        return
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("slot", choices=(*SLOTS, TEMPORAL_SLOT, DIRECTED_SLOT))
    run_slot(parser.parse_args().slot)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
        sys.exit(f"film vision: {error}")
