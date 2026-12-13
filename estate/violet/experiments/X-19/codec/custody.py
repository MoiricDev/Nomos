#!/usr/bin/env python3
"""X-19 independent source and bounded native custody.

prepare GENERATOR_JSONL NEW_PRIVATE_DIR freezes input and writes a Rust harness.
seal PRIVATE_DIR NATIVE_OUTPUT validates the 81-value output for every program
and writes train/dev/test projections and private truth. Rust compilation and
execution are deliberately external to this script.

Private truth schema violet/x19-truth/v1: domain (x-major coordinates), programs
mapping opaque id to root, family, split, stratum, role and verified outputs,
and witnesses mapping root to differing input coordinates. Projections contain
only {id,v}, where v is the canonical ten-integer source-derived tuple.
"""

import ast
import collections
import hashlib
import json
import os
import pathlib
import re
import sys

DOMAIN = [(x, y) for x in range(-4, 5) for y in range(-4, 5)]
MIN = (0, -3, -20, -3, -3, -4, -1, -5, 0, 0)
MAX = (3, 3, 20, 3, 3, 4, 1, 5, 1, 1)
PARAM = ("a", "b", "c", "m", "n", "h", "cross", "delta", "inclusive")
PAT = re.compile(
    "\\s*fn\\s+eval\\s*\\(\\s*x\\s*:\\s*i32\\s*,\\s*y\\s*:\\s*i32\\s*\\)\\s*->\\s*i32\\s*\\{\\s*if\\s+(.+?)\\s*\\{\\s*(.+?)\\s*\\}\\s*else\\s*\\{\\s*(.+?)\\s*\\}\\s*\\}\\s*\\Z",
    re.S,
)
CMP = re.compile("(.+?)\\s*(>=|<=|>|<)\\s*(.+)\\Z", re.S)


def sha(b):
    return hashlib.sha256(b).hexdigest()


def encode(x):
    return (json.dumps(x, sort_keys=True, separators=(",", ":")) + "\n").encode()


def save(root, name, b):
    fd = os.open(root / name, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 384)
    with os.fdopen(fd, "wb") as f:
        f.write(b)
        f.flush()
        os.fsync(f.fileno())
    print(name, sha(b))


def poly(expr):

    def plus(a, b, sign=1):
        z = a.copy()
        for k, v in b.items():
            z[k] = z.get(k, 0) + sign * v
        return {k: v for k, v in z.items() if v}

    def go(n):
        if isinstance(n, ast.Constant) and type(n.value) is int:
            return {(0, 0): n.value}
        if isinstance(n, ast.Name) and n.id in ("x", "y"):
            return {(1, 0) if n.id == "x" else (0, 1): 1}
        if isinstance(n, ast.UnaryOp) and isinstance(n.op, (ast.UAdd, ast.USub)):
            v = go(n.operand)
            return v if isinstance(n.op, ast.UAdd) else {k: -x for k, x in v.items()}
        if isinstance(n, ast.BinOp) and isinstance(n.op, (ast.Add, ast.Sub)):
            return plus(go(n.left), go(n.right), -1 if isinstance(n.op, ast.Sub) else 1)
        if isinstance(n, ast.BinOp) and isinstance(n.op, ast.Mult):
            a, b = (go(n.left), go(n.right))
            z = {}
            for (x, y), v in a.items():
                for (u, w), t in b.items():
                    k = (x + u, y + w)
                    assert k in ((0, 0), (1, 0), (0, 1), (1, 1)), "nonlinear term"
                    z[k] = z.get(k, 0) + v * t
            return {k: v for k, v in z.items() if v}
        raise ValueError("unsupported expression")

    return go(ast.parse(expr.strip(), mode="eval").body)


def get(p, k):
    return p.get(k, 0)


def parse_source(source):
    m = PAT.fullmatch(source)
    assert m, "unsupported Rust source"
    guard = CMP.fullmatch(m[1])
    assert guard, "unsupported predicate"
    left, op, right = guard.groups()
    l = poly(left)
    r = poly(right)
    for k, v in r.items():
        l[k] = l.get(k, 0) - v
    l = {k: v for k, v in l.items() if v}
    assert all((k in ((0, 0), (1, 0), (0, 1)) for k in l))
    a, b, c = (get(l, (1, 0)), get(l, (0, 1)), -get(l, (0, 0)))
    yes, no = (poly(m[2]), poly(m[3]))
    if op in ("<", "<="):
        yes, no = (no, yes)
        inclusive = op == "<"
    else:
        inclusive = op == ">="
    assert all((k in ((0, 0), (1, 0), (0, 1), (1, 1)) for k in set(yes) | set(no)))
    keys = ((1, 0), (0, 1), (1, 1))
    assert all((get(yes, k) == get(no, k) for k in keys))
    v = (
        a,
        b,
        c,
        get(yes, (1, 0)),
        get(yes, (0, 1)),
        get(yes, (0, 0)),
        get(yes, (1, 1)),
        get(no, (0, 0)) - get(yes, (0, 0)),
        int(inclusive),
        int(op in ("<", "<=")),
    )
    assert all((lo <= x <= hi for x, lo, hi in zip(v, MIN, MAX)))
    return v


def records(raw):
    rows = [json.loads(x) for x in raw.splitlines()]
    assert rows
    roots = set()
    ids = set()
    out = []
    families = collections.defaultdict(collections.Counter)
    for row in rows:
        assert set(row) == {"root", "family", "split", "stratum", "params", "members"}
        root = row["root"]
        family = row["family"]
        split = row["split"]
        stratum = row["stratum"]
        assert (
            isinstance(root, str)
            and root
            and (root not in roots)
            and isinstance(family, str)
            and family
            and (split in ("train", "dev", "test"))
            and (stratum in ("ordinary", "single_witness"))
        )
        roots.add(root)
        families[family][split, stratum] += 1
        p = row["params"]
        assert set(p) == set(PARAM)
        assert (
            all((type(p[k]) is int for k in PARAM[:-1]))
            and type(p["inclusive"]) is bool
        )
        expected = tuple((int(p[k]) for k in PARAM))
        assert expected[7] != 0
        members = row["members"]
        assert len(members) == 3 and {m["role"] for m in members} == {
            "anchor",
            "equivalent",
            "near",
        }
        for m in members:
            assert (
                set(m) == {"id", "role", "source"}
                and isinstance(m["id"], str)
                and m["id"]
                and (m["id"] not in ids)
                and isinstance(m["source"], str)
            )
            ids.add(m["id"])
            v = parse_source(m["source"])
            want = expected[:-1] + (
                expected[-1] ^ (m["role"] == "near"),
                int(m["role"] == "equivalent"),
            )
            assert v == want, ("source tuple mismatch", root, m["role"])
            oid = sha(("violet/x19/id/v1\x00" + root + "\x00" + m["id"]).encode())
            out.append((oid, row, m, v))
    assert len(families) == 16
    assert collections.Counter(
        (next(iter({k[0] for k in c})) for c in families.values())
    ) == {"train": 8, "dev": 2, "test": 6}
    for c in families.values():
        splits = {k[0] for k in c}
        assert len(splits) == 1
        split = next(iter(splits))
        assert (
            c[split, "ordinary"] == 32
            and c[split, "single_witness"] == (8 if split == "test" else 0)
            and (sum(c.values()) == (40 if split == "test" else 32))
        )
    assert len({x[0] for x in out}) == len(out)
    return out


def values(v):
    a, b, c, m, n, h, cross, delta, inclusive, form = v
    return tuple(
        (
            m * x
            + n * y
            + h
            + cross * x * y
            + (
                0
                if (a * x + b * y - c >= 0 if inclusive else a * x + b * y - c > 0)
                else delta
            )
            for x, y in DOMAIN
        )
    )


def prepare(src, dest):
    raw = pathlib.Path(src).read_bytes()
    programs = records(raw)
    root = pathlib.Path(dest)
    root.mkdir(mode=448)
    os.chmod(root, 448)
    save(root, "groups.jsonl", raw)
    lines = ["#![allow(dead_code,unused_imports,unused_variables)]"]
    for i, (_, _, m, _) in enumerate(programs):
        lines.append(
            f"mod p{i} {{\n{m['source']}\npub fn invoke(x:i32,y:i32)->i32 {{ eval(x,y) }}\n}}"
        )
    lines.append("fn main() {")
    for i, (id, _, _, _) in enumerate(programs):
        lines.append(
            f'print!("{id}");for x in -4i32..=4 {{for y in -4i32..=4 {{print!(" {{}}",p{i}::invoke(x,y));}}}}println!();'
        )
    lines.append("}")
    h = ("\n".join(lines) + "\n").encode()
    save(root, "harness.rs", h)
    save(
        root,
        "manifest.json",
        encode(
            {
                "schema": "violet/x19-custody-manifest/v1",
                "groups_sha256": sha(raw),
                "harness_sha256": sha(h),
                "programs": len(programs),
                "roots": len(programs) // 3,
            }
        ),
    )


def seal(dest, native):
    root = pathlib.Path(dest)
    raw = (root / "groups.jsonl").read_bytes()
    manifest = json.loads((root / "manifest.json").read_bytes())
    assert manifest["groups_sha256"] == sha(raw) and manifest["harness_sha256"] == sha(
        (root / "harness.rs").read_bytes()
    )
    programs = records(raw)
    native_raw = pathlib.Path(native).read_bytes()
    lines = native_raw.splitlines()
    assert len(lines) == len(programs)
    actual = {}
    for line in lines:
        parts = line.decode("ascii").split()
        assert (
            len(parts) == 82
            and re.fullmatch("[0-9a-f]{64}", parts[0])
            and (parts[0] not in actual)
        )
        actual[parts[0]] = tuple((int(v) for v in parts[1:]))
    assert set(actual) == {x[0] for x in programs}
    projection = collections.defaultdict(list)
    truth = {}
    groups = collections.defaultdict(dict)
    source_roots = {}
    behavior_roots = {}
    for id, row, m, v in programs:
        out = actual[id]
        assert out == values(v), ("native behavior mismatch", id)
        source = m["source"]
        assert source not in source_roots or source_roots[source] == row["root"]
        source_roots[source] = row["root"]
        assert out not in behavior_roots or behavior_roots[out] == row["root"]
        behavior_roots[out] = row["root"]
        groups[row["root"]][m["role"]] = out
        projection[row["split"]].append({"id": id, "v": list(v)})
        truth[id] = {
            "root": row["root"],
            "family": row["family"],
            "split": row["split"],
            "stratum": row["stratum"],
            "role": m["role"],
            "outputs": list(out),
        }
    witnesses = {}
    strata = {r["root"]: r["stratum"] for _, r, _, _ in programs}
    for group_id, vals in groups.items():
        assert vals["anchor"] == vals["equivalent"]
        diff = [
            list(DOMAIN[i])
            for i, (x, y) in enumerate(zip(vals["anchor"], vals["near"]))
            if x != y
        ]
        assert len(diff) == 1 if strata[group_id] == "single_witness" else len(diff) >= 2
        witnesses[group_id] = diff
    for split, expected in [("train", 768), ("dev", 192), ("test", 720)]:
        rows = projection[split]
        assert len(rows) == expected
        save(
            root,
            split + ".jsonl",
            b"".join((encode(x) for x in sorted(rows, key=lambda x: x["id"]))),
        )
    save(
        root,
        "truth.json",
        encode(
            {
                "schema": "violet/x19-truth/v1",
                "domain": [list(x) for x in DOMAIN],
                "programs": truth,
                "witnesses": witnesses,
                "native_sha256": sha(native_raw),
                "groups_sha256": sha(raw),
            }
        ),
    )
    save(
        root,
        "sealed-manifest.json",
        encode(
            {
                "schema": "violet/x19-sealed-manifest/v1",
                "files": {
                    name: sha((root / name).read_bytes())
                    for name in (
                        "groups.jsonl",
                        "harness.rs",
                        "manifest.json",
                        "train.jsonl",
                        "dev.jsonl",
                        "test.jsonl",
                        "truth.json",
                    )
                },
                "native_sha256": sha(native_raw),
            }
        ),
    )
    print(
        "verified roots",
        len(groups),
        "programs",
        len(programs),
        "cross-root behaviors",
        len(behavior_roots),
    )


def grade(dest, predictions):
    root = pathlib.Path(dest)
    sealed = json.loads((root / "sealed-manifest.json").read_bytes())
    assert sealed["schema"] == "violet/x19-sealed-manifest/v1"
    for name, h in sealed["files"].items():
        assert sha((root / name).read_bytes()) == h, ("sealed file mismatch", name)
    t = json.loads((root / "truth.json").read_bytes())
    assert t["schema"] == "violet/x19-truth/v1"
    truth = t["programs"]
    vectors = {}
    for split in ("dev", "test"):
        for line in (root / (split + ".jsonl")).read_bytes().splitlines():
            row = json.loads(line)
            assert (
                set(row) == {"id", "v"}
                and row["id"] not in vectors
                and (truth[row["id"]]["split"] == split)
            )
            vectors[row["id"]] = tuple(row["v"])
    relevant = {id for id, x in truth.items() if x["split"] in ("dev", "test")}
    assert set(vectors) == relevant
    roster = (
        {("lossless", 26, 0)}
        | {
            (arm, bits, seed)
            for arm in ("rvq", "joint_shared", "joint_fit")
            for bits in (20, 30)
            for seed in (11, 23, 47)
        }
        | {
            (arm, bits, seed)
            for arm in ("guard_protected", "guard_joint")
            for bits in (24, 30)
            for seed in (11, 23, 47)
        }
    )
    raw = pathlib.Path(predictions).read_bytes()
    pred = {}
    unique = collections.defaultdict(lambda: collections.defaultdict(set))
    for line in raw.splitlines():
        x = json.loads(line)
        assert set(x) == {"split", "id", "arm", "bits", "seed", "code", "decoded"}
        id = x["id"]
        key = (x["arm"], x["bits"], x["seed"])
        assert (
            id in relevant
            and x["split"] == truth[id]["split"]
            and (key in roster)
            and (type(x["bits"]) is int)
            and (type(x["seed"]) is int)
            and ((id, key) not in pred)
        )
        code = x["code"]
        decoded = x["decoded"]
        assert (
            type(code) is list
            and type(decoded) is list
            and (len(decoded) == 10)
            and all(
                (
                    type(q) is int and lo <= q <= hi
                    for q, lo, hi in zip(decoded, MIN, MAX)
                )
            )
        )
        arm, bits, seed = key
        if arm == "lossless":
            value = 0
            for q, lo, hi in zip(vectors[id], MIN, MAX):
                value = value * (hi - lo + 1) + (q - lo)
            assert code == [value] and tuple(decoded) == vectors[id]
        elif arm in ("guard_protected", "guard_joint"):
            v = vectors[id]
            assert (
                len(code) == 10
                and code[:4] == [v[0], v[1] + 3, v[2] + 20, v[8]]
                and all(
                    (
                        type(q) is int and 0 <= q < (4 if bits == 24 else 8)
                        for q in code[4:]
                    )
                )
                and (
                    (decoded[0], decoded[1], decoded[2], decoded[8])
                    == (v[0], v[1], v[2], v[8])
                )
            )
        else:
            assert len(code) == 10 and all(
                (type(q) is int and 0 <= q < (4 if bits == 20 else 8) for q in code)
            )
        assert all((type(q) is int for q in code))
        pred[id, key] = (tuple(code), tuple(decoded))
        for i, q in enumerate(code):
            unique[x["split"], key][i].add(q)
    assert len(pred) == len(relevant) * len(roster)
    groups = collections.defaultdict(dict)
    for id in relevant:
        groups[truth[id]["root"]][truth[id]["role"]] = id
    assert all((set(r) == {"anchor", "equivalent", "near"} for r in groups.values()))
    summary = collections.defaultdict(collections.Counter)
    family = collections.defaultdict(collections.Counter)
    code_buckets = collections.defaultdict(list)
    for id in relevant:
        tr = truth[id]
        orig = vectors[id]
        actual = tuple(tr["outputs"])
        for key in roster:
            code, v = pred[id, key]
            code_buckets[tr["split"], tr["stratum"], key, code].append((id, actual))
            scope = (tr["split"], tr["stratum"], *key)
            fam = (tr["split"], tr["stratum"], tr["family"], *key)
            for d, k in ((summary, scope), (family, fam)):
                d[k]["programs"] += 1
                d[k]["coordinate_exact"] += v == orig
                d[k]["behavior_exact"] += values(v) == actual
    for roles in groups.values():
        a, e, n = (roles[x] for x in ("anchor", "equivalent", "near"))
        tr = truth[a]
        for key in roster:
            ca, va = pred[a, key]
            cn, vn = pred[n, key]
            scope = (tr["split"], tr["stratum"], *key)
            fam = (tr["split"], tr["stratum"], tr["family"], *key)
            for d, k in ((summary, scope), (family, fam)):
                d[k]["roots"] += 1
                d[k]["anchor_near_code_collisions"] += ca == cn
                d[k]["anchor_near_behavior_collisions"] += values(va) == values(vn)
    collision = collections.defaultdict(collections.Counter)
    for (split, stratum, key, code), entries in code_buckets.items():
        if len(entries) < 2:
            continue
        behaviors = collections.Counter((v for id, v in entries))
        c = collision[split, stratum, *key]
        c["colliding_code_groups"] += 1
        c["same_behavior_pairs"] += sum((n * (n - 1) // 2 for n in behaviors.values()))
        c["different_behavior_pairs"] += len(entries) * (len(entries) - 1) // 2 - sum(
            (n * (n - 1) // 2 for n in behaviors.values())
        )
        if len(behaviors) > 1:
            c["different_behavior_code_groups"] += 1
            c["different_behavior_programs"] += len(entries)
        else:
            c["same_behavior_only_code_groups"] += 1
            c["same_behavior_only_programs"] += len(entries)

    def rowify(d):
        return [{"key": list(k), **dict(v)} for k, v in sorted(d.items())]

    overall = collections.defaultdict(collections.Counter)
    for (split, stratum, *key), counts in summary.items():
        overall[split, *key].update(counts)
    gate = [
        {
            "key": list(k),
            "passes": v["behavior_exact"] == v["programs"]
            and v["anchor_near_code_collisions"] == 0
            and (v["anchor_near_behavior_collisions"] == 0),
        }
        for k, v in sorted(overall.items())
        if k[0] == "test"
    ]
    output = {
        "schema": "violet/x19-codec-score/v1",
        "predictions_sha256": sha(raw),
        "sealed_manifest_sha256": sha((root / "sealed-manifest.json").read_bytes()),
        "overall": rowify(overall),
        "strata": rowify(summary),
        "families": rowify(family),
        "test_gates": gate,
        "cross_program_code_collisions": rowify(collision),
        "input_sizes": {
            "prediction_bytes": len(raw),
            "prediction_rows": len(raw.splitlines()),
            "projection_bytes": {
                split: (root / (split + ".jsonl")).stat().st_size
                for split in ("dev", "test")
            },
            "projection_rows": {
                split: sum((1 for _ in (root / (split + ".jsonl")).open("rb")))
                for split in ("dev", "test")
            },
        },
        "code_use": [
            {
                "key": [split, *key],
                "unique_values_per_coordinate": {
                    str(i): len(vals) for i, vals in sorted(bypos.items())
                },
            }
            for (split, key), bypos in sorted(unique.items())
        ],
    }
    print(json.dumps(output, sort_keys=True, indent=2))


if __name__ == "__main__":
    if len(sys.argv) != 4 or sys.argv[1] not in ("prepare", "seal", "grade"):
        raise SystemExit(
            "usage: custody.py prepare GENERATOR_JSONL NEW_PRIVATE_DIR | seal PRIVATE_DIR NATIVE_OUTPUT | grade PRIVATE_DIR PREDICTIONS"
        )
    {"prepare": prepare, "seal": seal, "grade": grade}[sys.argv[1]](
        sys.argv[2], sys.argv[3]
    )
