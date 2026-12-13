"""Freeze the detector proposals, associate the checkpoints, and seed the tracker."""
from argparse import ArgumentParser
from pathlib import Path
import json
import os
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from project import ORIENTATIONS, digest, input_path, read_json, require, seal, verify, wire


def valid_box(box):
    return (isinstance(box, list) and len(box) == 4 and all(type(x) is int for x in box)
            and 0 <= box[0] < box[2] <= 1_000_000 and 0 <= box[1] < box[3] <= 1_000_000)


def lanes(folder, proof, projection):
    path = folder / "receipt.json"
    verify(path, proof)
    receipt = read_json(path)
    binding = projection / "binding.json"
    require(receipt["status"] == "passed" and digest(binding) == receipt["binding_sha256"], "unbound inference")
    commitments = read_json(binding)["manifests"]
    data = {}
    for mode in ORIENTATIONS:
        manifest = input_path(projection / mode, "clips.json")
        lane = receipt["orientations"][mode]
        require(lane["manifest_sha256"] == commitments[mode], "unbound lane")
        verify(manifest, commitments[mode])
        cases = read_json(manifest)["cases"]
        result = input_path(folder, f"{mode}.jsonl")
        verify(result, lane["prediction_sha256"])
        with result.open("rb") as stream:
            lines = stream.read(256 * 1024 + 1)
        require(len(lines) <= 256 * 1024, "oversized output")
        rows = [json.loads(line) for line in lines.splitlines()]
        require(len(cases) == len(rows) == lane["count"], "wrong lane extent")
        predictions = {}
        for row, case in zip(rows, cases, strict=True):
            ident = case["id"]
            require(row["id"] == ident and row["rgb_sha256"] == case["rgb_sha256"]
                    and ident not in predictions, "broken lane identity")
            predictions[ident] = (row, case)
        data[mode] = predictions
    return data


def detections(row):
    lists = row["detections"]
    require(isinstance(lists, list) and len(lists) == 4, "expected four checkpoint predictions")
    for values in lists:
        require(isinstance(values, list) and len(values) <= 5, "too many checkpoint proposals")
        previous = 1_000_000
        seen = set()
        for proposal in values:
            box, score = proposal["box_ppm"], proposal["score_ppm"]
            require(set(proposal) == {"box_ppm", "score_ppm"} and valid_box(box) and tuple(box) not in seen
                    and type(score) is int and 400_000 <= score <= previous, "invalid checkpoint detection")
            previous = score
            seen.add(tuple(box))
    return lists


def region_score(a, b):
    if a is None or b is None:
        return 0
    x0, y0, x1, y1 = a
    u0, v0, u1, v1 = b
    intersection = max(0, min(x1, u1) - max(x0, u0)) * max(0, min(y1, v1) - max(y0, v0))
    union = (x1 - x0) * (y1 - y0) + (u1 - u0) * (v1 - v0) - intersection
    return 350_000 * intersection // union


def associated(lists):
    choices = [values or [{"box_ppm": None, "score_ppm": 0}] for values in lists]
    states = [(item["score_ppm"], (i,)) for i, item in enumerate(choices[0])]
    for prior, current in zip(choices, choices[1:]):
        states = [
            min(((score + item["score_ppm"] + region_score(prior[j]["box_ppm"], item["box_ppm"]), path + (i,))
                 for j, (score, path) in enumerate(states)), key=lambda pair: (-pair[0], pair[1]))
            for i, item in enumerate(current)
        ]
    _, path = min(states, key=lambda pair: (-pair[0], pair[1]))
    return [options[i]["box_ppm"] for i, options in zip(path, choices, strict=True)]


def first(values):
    return values[0]["box_ppm"] if values else None


def detector_lanes(root, proof):
    return lanes(root / "main/gpu-v1", proof, root / "main/input")


def prepare(root, proof):
    offline = root / "main/input"
    data = detector_lanes(root, proof)
    basis = read_json(offline / "binding.json")
    output = root / "detected/input"
    output.mkdir(parents=True, mode=0o700)
    manifests, retained, counts = {}, set(), {}
    for mode in ORIENTATIONS:
        destination = output / mode
        destination.mkdir(mode=0o700)
        rows = []
        for ident, (row, case) in data[mode].items():
            seed = first(detections(row)[0])
            if seed is None:
                continue
            pixels = input_path(offline / mode, f"{ident}.rgb")
            verify(pixels, case["rgb_sha256"])
            os.link(pixels, destination / pixels.name, follow_symlinks=False)
            rows.append({k: v for k, v in case.items() if k != "query"} | {"seed_ppm": seed})
            retained.add((mode, ident))
        counts[mode] = len(rows)
        manifest = destination / "clips.json"
        seal(manifest, wire({"schema": "violet-object-motion-input-v1", "cases": rows}))
        manifests[mode] = digest(manifest)
    require(all(counts.values()), "detector supplied no starting location in an entire orientation")
    binding = output / "binding.json"
    seal(binding, wire(basis | {"manifests": manifests,
                               "rows": [row for row in basis["rows"] if (row["mode"], row["id"]) in retained]}))
    result = {"detect_receipt_sha256": proof, "binding_sha256": digest(binding), "counts": counts}
    seal(output / "handoff.json", wire(result))
    print(wire(result).decode(), end="")


def track(pair, seed):
    row, case = pair
    track = row["arms"]["learned"]
    require(len(track) == 4 and track[0] == seed == case["seed_ppm"]
            and all(box is None or valid_box(box) for box in track), "tracker seed changed")
    return track


def combine(root, proof, detected_pin, reference_pin):
    detection = detector_lanes(root, proof)
    tracked = lanes(root / "detected/gpu-v1", detected_pin, root / "detected/input")
    reference = lanes(root / "reference/gpu-v1", reference_pin, root / "reference/input")
    output = root / "combined"
    output.mkdir(mode=0o700)
    pins = {}
    for mode in ORIENTATIONS:
        rows = []
        for ident, (reply, case) in detection[mode].items():
            boxes = detections(reply)
            seed = first(boxes[0])
            require((ident in tracked[mode]) == (seed is not None), "tracker roster differs from detected seeds")
            projected = track(tracked[mode][ident], seed) if seed is not None else [None] * 4
            control = reference[mode][ident]
            require(control[0]["rgb_sha256"] == case["rgb_sha256"]
                    and (seed is None or tracked[mode][ident][0]["rgb_sha256"] == case["rgb_sha256"]),
                    "tracker output bound to other pixels")
            rows.append({"id": ident, "rgb_sha256": case["rgb_sha256"], "arms": {
                "detector_static": [seed] * 4,
                "detector_frame": [first(options) for options in boxes],
                "detector_associated": associated(boxes),
                "detector_track": projected,
                "reference_track": track(control, control[1]["seed_ppm"]),
            }})
        trace = output / f"{mode}.jsonl"
        seal(trace, b"".join(map(wire, rows)))
        pins[mode] = digest(trace)
    receipt = {"schema": "violet-named-object-motion-comparison-v1",
               "binding_sha256": digest(root / "main/input/binding.json"), "predictions_sha256": pins,
               "inputs_sha256": {"detector": proof, "detected": detected_pin, "reference": reference_pin}}
    seal(output / "receipt.json", wire(receipt))
    print(digest(output / "receipt.json"))


if __name__ == "__main__":
    args = ArgumentParser(description=__doc__)
    args.add_argument("stage", choices=("prepare", "combine"))
    args.add_argument("root", type=Path)
    args.add_argument("proof")
    args.add_argument("detected_pin", nargs="?")
    args.add_argument("reference_pin", nargs="?")
    a = args.parse_args()
    if a.stage == "prepare":
        prepare(a.root, a.proof)
    else:
        combine(a.root, a.proof, a.detected_pin, a.reference_pin)
