"""Freeze a matched set of separately sealed template and learned tracks."""
from argparse import ArgumentParser
import json
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
from media import digest, read_json, seal, verify, wire


ARM_SETS = {"classical": {"static", "anchor", "sequential"}, "learned": {"learned"}}
LIMIT = 256 * 1024


def load_trace(path, expected_sha, manifest, arms):
    verify(path, expected_sha)
    with path.open("rb") as stream:
        payload = stream.read(LIMIT + 1)
    if len(payload) > LIMIT:
        raise ValueError("oversized tracking output")
    rows = {}
    expected = {row["id"]: row["rgb_sha256"] for row in manifest["cases"]}
    for line in payload.splitlines():
        row = json.loads(line)
        ident = row["id"]
        if (set(row) != {"id", "rgb_sha256", "arms"} or ident not in expected or ident in rows
                or row["rgb_sha256"] != expected[ident] or set(row["arms"]) != arms):
            raise ValueError("candidate trace does not match its manifest")
        rows[ident] = row
    if rows.keys() != expected.keys():
        raise ValueError("incomplete candidate trace")
    return rows


def combine(projection, binding_sha, classical, classical_sha, learned, learned_sha, output):
    binding_path = projection / "binding.json"
    verify(binding_path, binding_sha)
    binding = read_json(binding_path)
    sources = {"classical": (classical, classical_sha), "learned": (learned, learned_sha)}
    receipts = {}
    for name, (folder, pin) in sources.items():
        path = folder / "receipt.json"
        verify(path, pin)
        receipt = read_json(path)
        if receipt["binding_sha256"] != binding_sha:
            raise ValueError(f"mismatched tracking receipt for {name}")
        receipts[name] = receipt["orientations"]

    combined = {}
    for mode, manifest_sha in binding["manifests"].items():
        manifest_path = projection / mode / "clips.json"
        verify(manifest_path, manifest_sha)
        manifest = read_json(manifest_path)
        predictions = {}
        for name, (folder, _) in sources.items():
            receipt = receipts[name][mode]
            if (receipt["manifest_sha256"] != manifest_sha
                    or receipt["count"] != len(manifest["cases"])):
                raise ValueError(f"wrong recording for {mode} {name}")
            predictions[name] = load_trace(folder / f"{mode}.jsonl", receipt["prediction_sha256"],
                                           manifest, ARM_SETS[name])
        learned_tracks = predictions["learned"]
        combined[mode] = []
        for ident, row in predictions["classical"].items():
            combined[mode].append(dict(row, arms=row["arms"] | learned_tracks[ident]["arms"]))

    output.mkdir(mode=0o700)
    hashes = {}
    for mode, rows in combined.items():
        path = output / f"{mode}.jsonl"
        seal(path, b"".join(wire(row) for row in rows))
        hashes[mode] = digest(path)
    receipt = {"schema": "violet-object-motion-four-arm-v1", "binding_sha256": binding_sha,
               "predictions_sha256": hashes, "inputs_sha256": {name: pin for name, (_, pin) in sources.items()}}
    seal(output / "receipt.json", wire(receipt))
    print(digest(output / "receipt.json"))


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("projection", type=Path)
    parser.add_argument("binding_sha")
    parser.add_argument("classical", type=Path)
    parser.add_argument("classical_sha")
    parser.add_argument("learned", type=Path)
    parser.add_argument("learned_sha")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    combine(args.projection, args.binding_sha, args.classical, args.classical_sha,
            args.learned, args.learned_sha, args.output)
