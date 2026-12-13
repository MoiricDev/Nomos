#!/usr/bin/env python3
"""Independent X-18 fixture, native harness and frozen prediction custody.

prepare GEN_DIR NEW_ROOT checks finite semantics and seals public projections.
stage CUSTODY PREDICTIONS NEW_NATIVE_DIR emits an immutable deduplicated harness.
grade CUSTODY PREDICTIONS NATIVE_DIR NATIVE_OUTPUT verifies all native values
against independently calculated formulae before producing aggregate scores.
Compilation and model execution happen outside this script.
"""

import collections
import hashlib
import itertools
import json
import os
from pathlib import Path
import sys

DOMAIN = [(x, y) for x in range(-4, 5) for y in range(-4, 5)]
ALL_SLOTS = list(itertools.product(range(4), range(2), range(2), range(2)))
ARMS = (
    "denoise_reverse",
    "denoise_confidence",
    "mask_reverse",
    "mask_confidence",
    "ar_block",
)
ROSTER = {
    (arm, seed, passes) for arm in ARMS for seed in (11, 23, 47) for passes in (1, 2, 4)
} | {("grammar", 0, 0)}


def sha(data):
    return hashlib.sha256(data).hexdigest()


def encode(value):
    return (json.dumps(value, sort_keys=True, separators=(",", ":")) + "\n").encode()


def save(directory, name, data):
    fd = os.open(directory / name, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600)
    with os.fdopen(fd, "wb") as file:
        file.write(data)
        file.flush()
        os.fsync(file.fileno())
    print(name, sha(data), file=sys.stderr)


def slots_ok(slots):
    return (
        isinstance(slots, list)
        and len(slots) == 4
        and all(type(x) is int for x in slots)
        and 0 <= slots[0] < 4
        and all(0 <= x < 2 for x in slots[1:])
    )


def evaluate(p, slots, x, y):
    a, b, c, m, n, k, l, d, e = p
    cmp, sa, sb, sc = slots
    z = a * x + b * y - c
    test = (z >= 0, z > 0, z <= 0, z < 0)[cmp]
    base = m * x + (1 if sa == 0 else -1) * n * y
    return base + (
        (1 if sb == 0 else -1) * (k * x * y + d)
        if test
        else (1 if sc == 0 else -1) * (l * x * y + e)
    )


def signature(p, slots):
    return tuple(evaluate(p, slots, x, y) for x, y in DOMAIN)


def validate_groups(source_directory):
    rows = []
    hashes = {}
    ids, params, targets = set(), set(), set()
    families = collections.defaultdict(set)
    counts = collections.defaultdict(collections.Counter)
    for split, expected in (("train", 384), ("dev", 48), ("test", 144)):
        raw = (source_directory / (split + ".jsonl")).read_bytes()
        hashes[split] = sha(raw)
        lines = raw.splitlines()
        assert len(lines) == expected
        for line in lines:
            row = json.loads(line)
            assert set(row) == {
                "id",
                "family",
                "split",
                "stratum",
                "p",
                "slots",
                "probes",
            }
            id, family, stratum = row["id"], row["family"], row["stratum"]
            assert (
                isinstance(id, str)
                and id
                and id not in ids
                and isinstance(family, str)
                and family
            )
            assert row["split"] == split and stratum in ("identified", "ambiguous")
            ids.add(id)
            families[family].add(split)
            counts[split][stratum] += 1
            p, target, probes = row["p"], row["slots"], row["probes"]
            assert (
                isinstance(p, list)
                and len(p) == 9
                and all(type(v) is int for v in p)
                and tuple(p) not in params
            )
            params.add(tuple(p))
            assert slots_ok(target)
            assert isinstance(probes, list) and len(probes) == 6
            for probe in probes:
                assert (
                    isinstance(probe, list)
                    and len(probe) == 3
                    and all(type(v) is int for v in probe)
                    and tuple(probe[:2]) in DOMAIN
                )
                assert evaluate(p, target, *probe[:2]) == probe[2]
            assert len({tuple(z[:2]) for z in probes}) == 6
            behaviors = [signature(p, list(s)) for s in ALL_SLOTS]
            assert len(set(behaviors)) == 32
            target_behavior = signature(p, target)
            assert target_behavior not in targets
            targets.add(target_behavior)
            match = sum(
                all(evaluate(p, s, x, y) == expected for x, y, expected in probes)
                for s in ALL_SLOTS
            )
            assert match == 1 if stratum == "identified" else 2 <= match <= 8
            rows.append((row, match, target_behavior))
    for split, expected in (("train", 192), ("dev", 24), ("test", 72)):
        assert counts[split] == {"identified": expected, "ambiguous": expected}
    assert all(len(splits) == 1 for splits in families.values())
    assert collections.Counter(next(iter(v)) for v in families.values()) == {
        "train": 8,
        "dev": 2,
        "test": 6,
    }
    return rows, hashes


def prepare(source, dest):
    rows, hashes = validate_groups(Path(source))
    directory = Path(dest)
    directory.mkdir(mode=0o700)
    os.chmod(directory, 0o700)
    projections = collections.defaultdict(list)
    truth = {}
    for row, match, behavior in rows:
        id, split = row["id"], row["split"]
        item = {key: row[key] for key in ("id", "p", "probes")}
        if split == "train":
            item["slots"] = row["slots"]
        projections[split].append(item)
        truth[id] = {
            key: row[key]
            for key in ("split", "family", "stratum", "p", "slots", "probes")
        }
        truth[id]["matching_count"] = match
        truth[id]["behavior"] = list(behavior)
    for split in ("train", "dev", "test"):
        save(
            directory,
            split + ".jsonl",
            b"".join(
                encode(x) for x in sorted(projections[split], key=lambda x: x["id"])
            ),
        )
    save(
        directory,
        "truth.json",
        encode(
            {"schema": "violet/x18-edit-truth/v1", "domain": DOMAIN, "cases": truth}
        ),
    )
    names = ("train.jsonl", "dev.jsonl", "test.jsonl", "truth.json")
    save(
        directory,
        "manifest.json",
        encode(
            {
                "schema": "violet/x18-edit-manifest/v1",
                "source_sha256": hashes,
                "files": {name: sha((directory / name).read_bytes()) for name in names},
            }
        ),
    )


def load_custody(directory):
    manifest_raw = (directory / "manifest.json").read_bytes()
    manifest = json.loads(manifest_raw)
    assert manifest["schema"] == "violet/x18-edit-manifest/v1"
    for name, digest in manifest["files"].items():
        assert sha((directory / name).read_bytes()) == digest
    truth = json.loads((directory / "truth.json").read_bytes())
    assert truth["schema"] == "violet/x18-edit-truth/v1"
    cases = truth["cases"]
    held = {id: v for id, v in cases.items() if v["split"] in ("dev", "test")}
    for split in ("dev", "test"):
        rows = [
            json.loads(line)
            for line in (directory / (split + ".jsonl")).read_bytes().splitlines()
        ]
        assert len(rows) == len({r["id"] for r in rows})
        assert {r["id"] for r in rows} == {
            id for id, case in held.items() if case["split"] == split
        }
        assert all(
            set(r) == {"id", "p", "probes"}
            and all(r[k] == held[r["id"]][k] for k in ("p", "probes"))
            for r in rows
        )
    return held, sha(manifest_raw)


def load_predictions(path, held):
    raw = Path(path).read_bytes()
    predictions = {}
    for line in raw.splitlines():
        row = json.loads(line)
        assert set(row) == {
            "split",
            "id",
            "arm",
            "seed",
            "passes",
            "slots",
            "model_calls",
            "public_evals",
        }
        id = row["id"]
        run = (row["arm"], row["seed"], row["passes"])
        assert (
            id in held
            and row["split"] == held[id]["split"]
            and run in ROSTER
            and (id, run) not in predictions
        )
        assert all(
            type(row[k]) is int
            for k in ("seed", "passes", "model_calls", "public_evals")
        ) and slots_ok(row["slots"])
        assert row["model_calls"] == (0 if row["arm"] == "grammar" else row["passes"])
        assert row["public_evals"] == (192 if row["arm"] == "grammar" else 0)
        predictions[id, run] = row["slots"]
    assert len(predictions) == len(held) * len(ROSTER)
    return predictions, sha(raw)


def render(p, slots):
    a, b, c, m, n, k, l, d, e = p
    cmp, sa, sb, sc = slots
    op = (">=", ">", "<=", "<")[cmp]
    oa, ob, oc = tuple("+" if v == 0 else "-" for v in (sa, sb, sc))
    return f"let z=({a})*x+({b})*y-({c});let base=({m})*x {oa} ({n})*y;if z {op} 0 {{base {ob} (({k})*x*y+({d}))}} else {{base {oc} (({l})*x*y+({e}))}}"


def stage(custody, predictions_path, native_dest):
    held, manifest_hash = load_custody(Path(custody))
    predictions, prediction_hash = load_predictions(predictions_path, held)
    variants = {(id, tuple(case["slots"])) for id, case in held.items()} | {
        (id, tuple(slots)) for (id, _), slots in predictions.items()
    }
    variants = sorted(variants)
    directory = Path(native_dest)
    directory.mkdir(mode=0o700)
    os.chmod(directory, 0o700)
    lines = ["#![allow(unused_parens)]"]
    for index, (id, slots) in enumerate(variants):
        lines.append(
            f"fn f{index}(x:i64,y:i64)->i64 {{ {render(held[id]['p'], slots)} }}"
        )
    lines.append(
        "static FUNCTIONS:&[fn(i64,i64)->i64]=&["
        + ",".join(f"f{i}" for i in range(len(variants)))
        + "];"
    )
    lines.append(
        'fn main(){for (i,f) in FUNCTIONS.iter().enumerate(){print!("{}",i);for x in -4i64..=4{for y in -4i64..=4{print!(" {}",f(x,y));}}println!();}}'
    )
    source = ("\n".join(lines) + "\n").encode()
    save(directory, "harness.rs", source)
    save(
        directory,
        "manifest.json",
        encode(
            {
                "schema": "violet/x18-native-manifest/v1",
                "custody_manifest_sha256": manifest_hash,
                "predictions_sha256": prediction_hash,
                "harness_sha256": sha(source),
                "variants": [
                    {"id": id, "slots": list(slots)} for id, slots in variants
                ],
            }
        ),
    )


def grade(custody, predictions_path, native_path, output_path):
    held, custody_hash = load_custody(Path(custody))
    predictions, prediction_hash = load_predictions(predictions_path, held)
    directory = Path(native_path)
    manifest_raw = (directory / "manifest.json").read_bytes()
    manifest = json.loads(manifest_raw)
    assert (
        manifest["schema"] == "violet/x18-native-manifest/v1"
        and manifest["custody_manifest_sha256"] == custody_hash
        and manifest["predictions_sha256"] == prediction_hash
    )
    assert sha((directory / "harness.rs").read_bytes()) == manifest["harness_sha256"]
    variants = manifest["variants"]
    expected_variants = {(id, tuple(case["slots"])) for id, case in held.items()} | {
        (id, tuple(slots)) for (id, _), slots in predictions.items()
    }
    assert (
        len(variants) == len(expected_variants)
        and {(v["id"], tuple(v["slots"])) for v in variants} == expected_variants
    )
    raw = Path(output_path).read_bytes()
    lines = raw.splitlines()
    assert len(lines) == len(variants)
    native = {}
    for index, line in enumerate(lines):
        values = line.decode("ascii").split()
        assert len(values) == 82 and int(values[0]) == index
        v = variants[index]
        key = (v["id"], tuple(v["slots"]))
        behavior = tuple(int(z) for z in values[1:])
        assert behavior == signature(held[key[0]]["p"], key[1])
        native[key] = behavior
    counts = collections.defaultdict(collections.Counter)
    for (id, run), slots in predictions.items():
        case = held[id]
        target = native[id, tuple(case["slots"])]
        proposed = native[id, tuple(slots)]
        assert tuple(case["behavior"]) == target
        public = all(
            evaluate(case["p"], slots, x, y) == value for x, y, value in case["probes"]
        )
        exact = proposed == target
        for key in (
            (case["split"], "all", "all", *run),
            (case["split"], case["family"], case["stratum"], *run),
        ):
            counts[key].update(
                {
                    "cases": 1,
                    "valid_patch": 1,
                    "public_equivalent": public,
                    "exact_equivalent": exact,
                    "slot_exact": slots == case["slots"],
                    "public_and_exact": public and exact,
                }
            )
    print(
        json.dumps(
            {
                "schema": "violet/x18-edit-score/v1",
                "predictions_sha256": prediction_hash,
                "custody_manifest_sha256": custody_hash,
                "native_manifest_sha256": sha(manifest_raw),
                "native_output_sha256": sha(raw),
                "native_variants": len(variants),
                "counts": [
                    {"key": list(k), **dict(v)} for k, v in sorted(counts.items())
                ],
            },
            indent=2,
            sort_keys=True,
        )
    )


if __name__ == "__main__":
    if len(sys.argv) == 4 and sys.argv[1] == "prepare":
        prepare(*sys.argv[2:])
    elif len(sys.argv) == 5 and sys.argv[1] == "stage":
        stage(*sys.argv[2:])
    elif len(sys.argv) == 6 and sys.argv[1] == "grade":
        grade(*sys.argv[2:])
    else:
        raise SystemExit(
            "usage: custody.py prepare GEN_DIR NEW_ROOT | stage CUSTODY PREDICTIONS NEW_NATIVE_DIR | grade CUSTODY PREDICTIONS NATIVE_DIR NATIVE_OUTPUT"
        )
