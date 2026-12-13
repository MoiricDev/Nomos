#!/usr/bin/env python3
"""Project answer-free X-30 material into existing pinned local model runtimes."""

import argparse
import base64
import hashlib
from importlib.util import module_from_spec, spec_from_file_location
import json
import math
from pathlib import Path
import struct
import subprocess
import sys
from time import monotonic

from media import digest, input_path, read_json, read_projection, seal, verify, wire

HERE = Path(__file__).resolve().parent
EXPERIMENTS = HERE.parents[1]
X29 = EXPERIMENTS / "X-29"
HOST = Path("/data/violet")
RUNS = HOST / "x29-runs"
OFFLINE_SPEC = spec_from_file_location("violet_offline", EXPERIMENTS / "local-benchmarks/run.py")
OFFLINE = module_from_spec(OFFLINE_SPEC)
OFFLINE_SPEC.loader.exec_module(OFFLINE)

RUNTIME = HOST / "composite-v1/proposals/upstream"
PILLOW = HOST / "public-models/module-survey-01/latents/runtime"
LIB_NAMES = ("libstdc++.so.6", "libpthread.so.0", "libdl.so.2", "librt.so.1", "libz.so.1",
             "libbz2.so.1", "liblzma.so.5", "libcrypt.so.2", "libutil.so.1", "libgomp.so.1",
             "libexpat.so.1")
ENV = {"HOME": "/out", "HF_HOME": "/out", "HF_HUB_OFFLINE": "1", "TRANSFORMERS_OFFLINE": "1",
       "HF_HUB_DISABLE_TELEMETRY": "1", "PYTHONNOUSERSITE": "1", "TOKENIZERS_PARALLELISM": "false",
       "CUDA_VISIBLE_DEVICES": "", "OMP_NUM_THREADS": "4", "MKL_NUM_THREADS": "4"}
VISION_REFERENCES = {
    "vision": ("visual-control", "d039ab0d4b9311b617e8ffec1d06c8464364aeb3",
               "74dea5904032e5ae99a2e0eef5179e6ac0f1dedc3ab0c7c2a5d4d387c843203e"),
    "movie": ("video-control", "4aa02df83918538fc21cfaf576382fa20e489a80",
              "35aeab96e8513d9cc60ee08c1642dd121c86452c926ce3599b3317896a320396"),
}
SPEECH_HASHES = {
    "sonar_speech_encoder_eng.pt": "d3b2e96463fa3bce0bf4e957f9aac0c882e1b4dd7a6d2f8c8b9cc1f157af3e66",
    "sonar_text_decoder.pt": "20bcd4703962910c6e3c24be99082ec29f1fef6af2c0b1cf527a4cd705486aa0",
    "sentencepiece.source.256000.model": "14bb8dfb35c0ffdea7bc01e56cea38b9e3d5efcdcb9c251d6b40538e1aab555a",
}
MODEL_FILES = {
    "vision": ("added_tokens.json", "chat_template.json", "config.json", "generation_config.json",
               "merges.txt", "model.safetensors", "preprocessor_config.json", "processor_config.json",
               "special_tokens_map.json", "tokenizer.json", "tokenizer_config.json", "vocab.json"),
    "movie": ("config.json", "model.safetensors", "video_preprocessor_config.json"),
}
VISION_PROMPT = (
    "These four images show one scene at four successive times. "
    "State only one directly visible observation. Give names, positions or colors if legible."
)
BATCH_LIMITS = {"speech_encoder": (12, 360), "speech_decoder": (12, 360),
                "vision": (4, 360), "movie": (3, 420), "text": (12, 360)}
TEXT_REQUEST_FIELDS = {"id", "prompt", "max_new_tokens"}
METERED_REQUEST_FIELDS = TEXT_REQUEST_FIELDS | {"max_input_tokens"}
METERED_PREDICTION_FIELDS = {"id", "prompt_sha256", "prompt_tokens", "status",
                            "output_tokens", "peak_rss_kib"}


def hf_mounts(model, hashes):
    mounts = []
    for name, expected in hashes.items():
        path = input_path(model, name)
        verify(path, expected)
        mounts.append((path, f"/checkpoint/{name}"))
    return mounts


def profile(mode):
    if mode.startswith("speech_"):
        shared = RUNS / "sonar"
        source = RUNS / "sonar-speech/source"
        venv = shared / "venv"
        runtime = (venv / "bin/python").resolve(strict=True)
        mounts = [
            (runtime, "/runtime/python/bin/python3.12"),
            (runtime.parent.parent / "lib", "/runtime/python/lib"),
            (venv / "lib/python3.12/site-packages", "/runtime/packages"),
            (venv / "lib/libtbb.so.12", "/runtime/vendor/libtbb.so.12"),
            (Path("/usr/lib64"), "/lib64"),
            (X29 / "sonar-speech/cards", "/cards"),
        ]
        weights = ([source / "sonar_speech_encoder_eng.pt"] if mode == "speech_encoder" else
                   [shared / f"source/{name}" for name in ("sonar_text_decoder.pt",
                                                          "sentencepiece.source.256000.model")])
        hashes = {}
        for path in weights:
            name = path.name
            verify(path, SPEECH_HASHES[name])
            mounts.append((path, f"/weights/{name}"))
            hashes[name] = SPEECH_HASHES[name]
        env = {
            "PYTHONHOME": "/runtime/python", "PYTHONPATH": "/runtime/packages",
            "LANG": "C.UTF-8", "FAIRSEQ2_USER_ASSET_DIR": "/cards",
            "FAIRSEQ2_CACHE_DIR": "/out", "LD_LIBRARY_PATH": "/runtime/vendor:/runtime/packages/torch/lib:/lib64",
        }
        return mounts, env, hashes

    mounts = [
        (RUNTIME / "python/cpython-3.12-linux-x86_64-gnu", "/runtime/python"),
        (RUNTIME / "venv/lib/python3.12/site-packages", "/runtime/packages"),
    ]
    mounts.extend((Path("/usr/lib64") / name, f"/lib64/{name}") for name in LIB_NAMES)
    paths = ["/runtime/packages"]
    if mode == "text":
        spec = read_json(X29 / "h2/qwen-instruct-pins.json")
        hashes = spec["files"]
        mounts.extend(hf_mounts(RUNS / "h2/source/qwen-1.5b", hashes))
        return mounts, {"PYTHONPATH": ":".join(paths)}, {"revision": spec["revision"], **hashes}

    lane, revision, weights = VISION_REFERENCES[mode]
    checkout = RUNS / lane
    release = read_json(checkout / "model-manifest.json")
    hashes = {entry["path"]: entry["sha256"] for entry in release["files"]}
    if release["revision"] != revision or hashes["model.safetensors"] != weights:
        raise ValueError("model release differs from its prescribed version")
    hashes = {name: hashes[name] for name in MODEL_FILES[mode]}
    mounts.extend(hf_mounts(checkout / "model", hashes))
    mounts.extend((PILLOW / name, f"/runtime/pillow/{name}")
                  for name in ("PIL", "pillow.libs", "pillow-12.2.0.dist-info"))
    paths += ["/runtime/pillow"]
    if mode == "movie":
        vision = checkout / "runtime/torchvision"
        verify(vision.parent / "torchvision-0.23.0+cpu-cp312-cp312-manylinux_2_28_x86_64.whl",
               "ae459d4509d3b837b978dc6c66106601f916b6d2cda75c137e3f5f48324ce1da")
        deps = RUNS / "dynamics/assets/xlstm/deps"
        mounts.extend((deps / name, f"/runtime/deps/{name}") for name in (
            "transformers", "transformers-4.57.6.dist-info", "tokenizers", "tokenizers-0.22.2.dist-info"))
        mounts.append((vision, "/runtime/torchvision"))
        paths = ["/runtime/deps", "/runtime/torchvision", *paths]
    return mounts, {"PYTHONPATH": ":".join(paths)}, {"revision": revision, **hashes}


def valid_metered_request(row):
    return (set(row) == METERED_REQUEST_FIELDS
            and isinstance(row["id"], str)
            and isinstance(row["prompt"], str) and len(row["prompt"].encode()) <= 8192
            and type(row["max_input_tokens"]) is int and 1 <= row["max_input_tokens"] <= 1500
            and type(row["max_new_tokens"]) is int and 1 <= row["max_new_tokens"] <= 384)


def valid_text_request(row):
    if not isinstance(row, dict):
        return False
    if "max_input_tokens" in row:
        return valid_metered_request(row)
    return (set(row) == TEXT_REQUEST_FIELDS
            and 1 <= row["max_new_tokens"] <= 96 and len(row["prompt"].encode()) <= 8192)


def check_metered_prediction(request, row):
    status = row.get("status")
    fields = METERED_PREDICTION_FIELDS | {"text"} if status == "delivered" else METERED_PREDICTION_FIELDS
    if set(row) != fields or type(row["peak_rss_kib"]) is not int or row["peak_rss_kib"] < 1:
        raise ValueError("invalid metered text prediction schema")
    prompt_tokens, output_tokens = row["prompt_tokens"], row["output_tokens"]
    if type(prompt_tokens) is not int or type(output_tokens) is not int or prompt_tokens < 1:
        raise ValueError("invalid metered text token counts")
    if status == "delivered":
        if (prompt_tokens > request["max_input_tokens"]
                or not 0 <= output_tokens <= request["max_new_tokens"]
                or not isinstance(row["text"], str)
                or (output_tokens == 0 and row["text"] != "")):
            raise ValueError("invalid delivered metered text prediction")
    elif status != "context_limit" or prompt_tokens <= request["max_input_tokens"] or output_tokens != 0:
        raise ValueError("invalid rejected metered text prediction")


def check_prediction(requests, rows, mode):
    desired = [(r["id"], c) for r in requests for c in
               (("ordered", "reversed") if mode == "movie" else (None,))]
    if [(r["id"], r.get("condition")) for r in rows] != desired:
        raise ValueError("returned decisions differ from the frozen input order")
    wanted = {row["id"]: row for row in requests}
    for row in rows:
        matching = wanted[row["id"]]
        expected = matching.get("sha256", matching.get("vector_sha256"))
        if expected is not None and row.get("input_sha256") != expected:
            raise ValueError("model returned a different input digest")
        if "prompt" in matching and row.get("prompt_sha256") != hashlib.sha256(matching["prompt"].encode()).hexdigest():
            raise ValueError("model did not bind the request prompt")
        if mode == "text" and "max_input_tokens" in matching:
            check_metered_prediction(matching, row)


def inference(mode, rows, directory):
    if mode == "text":
        metered = [row for row in rows if "max_input_tokens" in row]
        if any(not valid_metered_request(row) for row in metered):
            raise ValueError("invalid bounded text inference request")
        if metered and len({row["id"] for row in rows}) != len(rows):
            raise ValueError("duplicate request identifier")
    directory.mkdir(mode=0o700)
    if not rows:
        seal(directory / "receipt.json", wire({"mode": mode, "status": "no_admitted_inputs", "rows": 0}))
        return []
    try:
        mounts, env, pins = profile(mode)
    except (OSError, ValueError, KeyError) as error:
        seal(directory / "receipt.json", wire({"mode": mode, "status": "unavailable_runtime",
                                               "reason": str(error), "requested": len(rows), "admitted": 0}))
        return []
    script = HERE / "native.py"
    mounts.append((script, "/candidate/native.py"))
    batch_size, timeout = BATCH_LIMITS[mode]
    successful, batches = [], []
    for group in range(0, len(rows), batch_size):
        requests = []
        inputs = []
        for index, projected in enumerate(rows[group:group+batch_size]):
            request = dict(projected)
            if "file" in request:
                file = Path(request["file"])
                verify(file, request["sha256"])
                request["file"] = f"/inputs/{index}{file.suffix}"
                inputs.append((file, request["file"]))
            requests.append(request)
        command = ["/runtime/python/bin/python3.12", "-B", "-s", "/candidate/native.py", mode]
        sandbox = OFFLINE.sandbox_argv(command, mounts + inputs, environment=ENV | env, dev_null=True)
        sandbox[1:1] = ["--dev-bind", "/dev/urandom", "/dev/urandom", "--proc", "/proc"]
        payload = wire(requests)
        started = monotonic()
        stdout = directory / f"batch-{group:04d}.stdout"
        stderr = directory / f"batch-{group:04d}.stderr"
        with stdout.open("xb") as out, stderr.open("xb") as err:
            try:
                result = subprocess.run(sandbox, input=payload, env={}, stdout=out, stderr=err, timeout=timeout)
                exit_code = result.returncode
            except subprocess.TimeoutExpired:
                exit_code = 124
            except OSError as error:
                err.write(str(error).encode())
                exit_code = 126
        elapsed = monotonic() - started
        stdout.chmod(0o400)
        stderr.chmod(0o400)
        failure = None
        if exit_code == 0:
            try:
                if stdout.stat().st_size > 1024 * 1024:
                    raise ValueError("model output exceeds its maximum length")
                predictions = [json.loads(line) for line in stdout.read_bytes().splitlines()]
                check_prediction(requests, predictions, mode)
                successful.extend(predictions)
            except (KeyError, TypeError, ValueError) as error:
                failure = str(error)
        batches.append({
            "offset": group, "requested": len(requests), "seconds": elapsed,
            "input_sha256": hashlib.sha256(payload).hexdigest(),
            "stdout_sha256": digest(stdout), "stderr_sha256": digest(stderr),
            "exit": exit_code, "invalid": failure,
        })
    seal(directory / "predictions.jsonl", b"".join(map(wire, successful)))
    seal(directory / "receipt.json", wire({
        "mode": mode, "requested": len(rows) * (2 if mode == "movie" else 1), "admitted": len(successful),
        "batches": batches, "artifacts": pins, "candidate_sha256": digest(script),
        "predictions_sha256": digest(directory / "predictions.jsonl"),
    }))
    return successful


def order_similarity(records):
    by_id = {}
    for row in records:
        by_id.setdefault(row["id"], {})[row["condition"]] = row
    result = {}
    for name, rows in by_id.items():
        if set(rows) != {"ordered", "reversed"}:
            continue
        ordered, reversed_frames = rows["ordered"], rows["reversed"]
        vectors = [struct.unpack("<1024f", base64.b64decode(row["pooled"], validate=True))
                   for row in (ordered, reversed_frames)]
        n, m = [math.sqrt(sum(x*x for x in vector)) for vector in vectors]
        cosine = sum(a*b for a, b in zip(*vectors, strict=True)) / (n*m) if n and m else None
        result[name] = {"pixel_changed": ordered["pixel_sha256"] != reversed_frames["pixel_sha256"],
                        "features_changed": ordered["features_sha256"] != reversed_frames["features_sha256"],
                        "mean_embedding_cosine": cosine}
    return result


def observations(directory, output, anchors=None, *, vision_provider=None):
    projection = read_projection(directory)
    output.mkdir(mode=0o700)
    speech_input, vision_input, movie_input = [], [], []
    rows = projection["windows"]
    ready = {row["id"] for row in rows if row["status"] == "ready"}
    admitted = set(anchors) if anchors is not None else ready if projection["synthetic"] else set()
    if not admitted <= {row["id"] for row in rows}:
        raise ValueError("deep window roster does not match projection")
    for row in rows:
        if row["id"] not in ready:
            continue
        name = row["id"]
        location = directory / name
        for segment in row["audio"]:
            file = input_path(location, segment["file"])
            speech_input.append({"id": f"{name}-{file.stem}", "file": str(file), "sha256": segment["sha256"]})
        for target, item in ((vision_input, row["contact"]), (movie_input, row["clip"] if name in admitted else None)):
            if item is not None:
                target.append({"id": name, "file": str(input_path(location, item["file"])), "sha256": item["sha256"]})
    for row in vision_input:
        row["prompt"] = VISION_PROMPT
    embeddings = inference("speech_encoder", speech_input, output / "speech-encode")
    text_rows = inference("speech_decoder", [row for row in embeddings if "vector" in row],
                          output / "speech-decode")
    if vision_provider is None:
        vision_rows = inference("vision", vision_input, output / "vision")
    else:
        vision_rows = vision_provider(vision_input, output / "vision")
    video_rows = inference("movie", movie_input, output / "movie")
    language = {row["id"]: row["text"] for row in text_rows}
    visual = {row["id"]: row["text"] for row in vision_rows}
    comparison = order_similarity(video_rows)
    events = {}
    for row in rows:
        name = row["id"]
        segments = {f'{name}-{Path(item["file"]).stem}': item for item in row.get("audio", [])}
        speech = [{"start_ms": item["start_ms"], "end_ms": item["end_ms"],
                   "text": language[segment], "sha256": item["sha256"]}
                  for segment, item in segments.items() if segment in language]
        events[name] = {
            "source_window": name, "start_ms": row["start_ms"], "end_ms": row["end_ms"],
            "projection_status": row["status"], "speech_segments": speech,
            "speech": " ".join(s["text"].strip() for s in speech if s["text"].strip()),
            "vision": visual.get(name), "temporal": comparison.get(name),
        }
    result = {
        "episode": projection["episode"], "synthetic": projection["synthetic"],
        "projection_sha256": digest(directory / "manifest.json"), "windows": events,
        "counts": {"windows": len(rows), "projected": len(ready), "speech_chunks": len(text_rows),
                   "expected_speech_chunks": len(speech_input), "vision_windows": len(visual),
                   "ordered_reversed_diagnostics": len(comparison), "planned_movie_windows": len(admitted)},
    }
    if projection.get("intake_only"):
        result["intake_only"] = True
    seal(output / "observations.json", wire(result))
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="operation", required=True)
    observe = commands.add_parser("observe")
    observe.add_argument("projection", type=Path)
    observe.add_argument("output", type=Path)
    observe.add_argument("--anchors", type=Path)
    text = commands.add_parser("text")
    text.add_argument("requests", type=Path)
    text.add_argument("output", type=Path)
    args = parser.parse_args()
    if args.operation == "observe":
        anchors = read_json(args.anchors) if args.anchors else None
        if anchors is not None and (not isinstance(anchors, list) or len(set(anchors)) != len(anchors)):
            raise ValueError("invalid frozen list of deep windows")
        summary = observations(args.projection, args.output, anchors)
        print(wire(summary["counts"]).decode(), end="")
    else:
        rows = read_json(args.requests)
        if not isinstance(rows, list) or not rows or any(not valid_text_request(row) for row in rows):
            raise ValueError("invalid bounded text inference request")
        if len({row["id"] for row in rows}) != len(rows):
            raise ValueError("duplicate request identifier")
        inference("text", rows, args.output)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        sys.exit(str(error))
