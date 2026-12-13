#!/usr/bin/env python3
"""Independent X-20 graph fixture custody; no learned model execution.

prepare GEN_DIR NEW_ROOT validates both path enumeration and DAG dynamic
programming, then emits training projections, source-only held projections,
private truth and a hash manifest. grade ROOT PREDICTIONS checks frozen outputs.
"""

import collections
import hashlib
import json
import os
from pathlib import Path
import sys


def sha(data):
    return hashlib.sha256(data).hexdigest()


def encode(value):
    return (json.dumps(value, sort_keys=True, separators=(",", ":")) + "\n").encode()


def write_new(directory, name, data):
    descriptor = os.open(directory / name, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600)
    with os.fdopen(descriptor, "wb") as file:
        file.write(data)
        file.flush()
        os.fsync(file.fileno())
    print(name, sha(data), file=sys.stderr)


def analyze(graph):
    assert set(graph) == {"n", "edges", "source", "target", "threshold"}
    n = graph["n"]
    source, target, threshold = (graph[k] for k in ("source", "target", "threshold"))
    assert type(n) is int and 2 <= n <= 1024
    assert all(type(z) is int for z in (source, target, threshold))
    assert 0 <= source < n and 0 <= target < n and source != target
    edges = graph["edges"]
    assert isinstance(edges, list) and edges
    adjacency = [[] for _ in range(n)]
    indegree = [0] * n
    edge_map = {}
    for edge in edges:
        assert isinstance(edge, list) and len(edge) == 3
        u, v, w = edge
        assert all(type(z) is int for z in edge)
        assert 0 <= u < n and 0 <= v < n and u != v and (u, v) not in edge_map
        edge_map[u, v] = w
        adjacency[u].append((v, w))
        indegree[v] += 1
    queue = collections.deque(i for i in range(n) if indegree[i] == 0)
    order = []
    while queue:
        u = queue.popleft()
        order.append(u)
        for v, _ in adjacency[u]:
            indegree[v] -= 1
            if indegree[v] == 0:
                queue.append(v)
    assert len(order) == n, "graph must be a DAG"
    # Explicit path enumeration and an independently computed topological DP.
    paths = []
    stack = [(source, 0, 0)]
    work = 0
    while stack:
        u, cost, depth = stack.pop()
        work += 1
        assert work <= 1000000, "path enumeration limit"
        if u == target:
            paths.append((cost, depth))
        else:
            stack.extend((v, cost + w, depth + 1) for v, w in adjacency[u])
    assert paths, "target must be reachable"
    distance = [None] * n
    distance[source] = 0
    for u in order:
        if distance[u] is None:
            continue
        for v, w in adjacency[u]:
            candidate = distance[u] + w
            if distance[v] is None or candidate < distance[v]:
                distance[v] = candidate
    optimum = min(cost for cost, _ in paths)
    assert distance[target] == optimum
    return optimum, {depth for _, depth in paths}, edge_map


def load_groups(source_directory):
    groups = []
    source_hashes = {}
    seen_roots, seen_ids = set(), set()
    graph_splits = {}
    family_splits = collections.defaultdict(set)
    split_depths = collections.defaultdict(collections.Counter)
    for split in ("train", "dev", "test"):
        data = (source_directory / (split + ".jsonl")).read_bytes()
        source_hashes[split] = sha(data)
        for line in data.splitlines():
            row = json.loads(line)
            assert set(row) == {"root", "split", "family", "depth", "cases"}
            root, family, depth = row["root"], row["family"], row["depth"]
            assert isinstance(root, str) and root and root not in seen_roots
            assert row["split"] == split and isinstance(family, str) and family
            assert type(depth) is int and depth in (1, 3, 5)
            seen_roots.add(root)
            family_splits[family].add(split)
            split_depths[split][depth] += 1
            cases = row["cases"]
            assert isinstance(cases, list) and len(cases) == 2
            checked = []
            for case in cases:
                assert set(case) == {"id", "graph", "yes", "optimal_cost"}
                case_id = case["id"]
                assert isinstance(case_id, str) and case_id and case_id not in seen_ids
                seen_ids.add(case_id)
                graph, yes, reported = case["graph"], case["yes"], case["optimal_cost"]
                assert type(yes) is bool and type(reported) is int
                optimum, depths, edge_map = analyze(graph)
                assert optimum == reported and depths == {depth}
                assert yes == (optimum <= graph["threshold"])
                graph_identity = {k: graph[k] for k in ("n", "source", "target")}
                graph_identity["edges"] = sorted(graph["edges"])
                graph_digest = sha(encode(graph_identity))
                assert (
                    graph_digest not in graph_splits
                    or graph_splits[graph_digest] == split
                )
                graph_splits[graph_digest] = split
                checked.append((case, edge_map))
            c1, c2 = (x[0] for x in checked)
            g1, g2 = c1["graph"], c2["graph"]
            assert all(g1[k] == g2[k] for k in ("n", "source", "target", "threshold"))
            e1, e2 = (x[1] for x in checked)
            assert e1.keys() == e2.keys() and sorted(e1.values()) == sorted(e2.values())
            differences = [e2[k] - e1[k] for k in e1 if e1[k] != e2[k]]
            assert sorted(differences) == [-1, 1]
            threshold = g1["threshold"]
            assert sorted([c1["optimal_cost"], c2["optimal_cost"]]) == [
                threshold,
                threshold + 1,
            ]
            assert {c1["yes"], c2["yes"]} == {True, False}
            groups.append(row)
    assert split_depths["train"] == {1: 160, 3: 160}
    assert split_depths["dev"] == {3: 64}
    assert sum(split_depths["test"].values()) == 192 and set(split_depths["test"]) <= {
        3,
        5,
    }
    test_families = collections.Counter(
        row["family"] for row in groups if row["split"] == "test"
    )
    assert len(test_families) == 6 and set(test_families.values()) == {32}
    return groups, source_hashes


def prepare(generator_directory, new_directory):
    source_directory = Path(generator_directory)
    groups, source_hashes = load_groups(source_directory)
    output_directory = Path(new_directory)
    output_directory.mkdir(mode=0o700)
    os.chmod(output_directory, 0o700)
    projected = collections.defaultdict(list)
    truth = {}
    for row in groups:
        for case in row["cases"]:
            case_id = case["id"]
            item = {"id": case_id, "graph": case["graph"]}
            if row["split"] == "train":
                item["cost"] = case["optimal_cost"]
            projected[row["split"]].append(item)
            truth[case_id] = {
                "root": row["root"],
                "split": row["split"],
                "family": row["family"],
                "depth": row["depth"],
                "graph": case["graph"],
                "yes": case["yes"],
                "optimal_cost": case["optimal_cost"],
            }
    for split in ("train", "dev", "test"):
        data = b"".join(
            encode(x) for x in sorted(projected[split], key=lambda x: x["id"])
        )
        write_new(output_directory, split + ".jsonl", data)
    write_new(
        output_directory,
        "truth.json",
        encode({"schema": "violet/x20-feedback-truth/v1", "cases": truth}),
    )
    files = {
        name: sha((output_directory / name).read_bytes())
        for name in ("train.jsonl", "dev.jsonl", "test.jsonl", "truth.json")
    }
    write_new(
        output_directory,
        "manifest.json",
        encode(
            {
                "schema": "violet/x20-feedback-manifest/v1",
                "source_sha256": source_hashes,
                "files": files,
                "roots": len(groups),
                "cases": len(truth),
            }
        ),
    )


LEARNED = (
    "float",
    "q2",
    "q4",
    "q6",
    "q8",
    "float_cast_q2",
    "float_cast_q4",
    "float_cast_q6",
    "float_cast_q8",
    "float_reset",
    "trace_float",
    "trace_q2",
    "trace_q4",
    "trace_q6",
    "trace_q8",
)


def grade(directory, predictions):
    custody_directory = Path(directory)
    manifest_raw = (custody_directory / "manifest.json").read_bytes()
    manifest = json.loads(manifest_raw)
    assert manifest["schema"] == "violet/x20-feedback-manifest/v1"
    for name, digest in manifest["files"].items():
        assert sha((custody_directory / name).read_bytes()) == digest
    truth = json.loads((custody_directory / "truth.json").read_bytes())["cases"]
    held = {k: v for k, v in truth.items() if v["split"] in ("dev", "test")}
    for split in ("dev", "test"):
        projection = [
            json.loads(line)
            for line in (custody_directory / (split + ".jsonl"))
            .read_bytes()
            .splitlines()
        ]
        assert {x["id"] for x in projection} == {
            k for k, v in held.items() if v["split"] == split
        }
        assert all(
            set(x) == {"id", "graph"} and x["graph"] == held[x["id"]]["graph"]
            for x in projection
        )
    roster = {
        (arm, seed, steps)
        for arm in LEARNED
        for seed in (11, 23, 47)
        for steps in (1, 3, 5)
    } | {("exact", 0, steps) for steps in (1, 3, 5)}
    raw = Path(predictions).read_bytes()
    results = {}
    for line in raw.splitlines():
        row = json.loads(line)
        assert set(row) == {
            "split",
            "id",
            "arm",
            "seed",
            "steps",
            "yes",
            "path",
            "edge_visits",
        }
        case_id = row["id"]
        run = (row["arm"], row["seed"], row["steps"])
        assert (
            case_id in held and row["split"] == held[case_id]["split"] and run in roster
        )
        assert type(row["seed"]) is int and type(row["steps"]) is int
        assert type(row["yes"]) is bool and type(row["edge_visits"]) is int
        assert row["edge_visits"] == row["steps"] * len(held[case_id]["graph"]["edges"])
        path = row["path"]
        assert type(path) is list and all(type(vertex) is int for vertex in path)
        assert (case_id, run) not in results
        graph = held[case_id]["graph"]
        weights = {(u, v): w for u, v, w in graph["edges"]}
        valid = (
            bool(path)
            and path[0] == graph["source"]
            and path[-1] == graph["target"]
            and all((u, v) in weights for u, v in zip(path, path[1:]))
        )
        cost = sum(weights[u, v] for u, v in zip(path, path[1:])) if valid else None
        boolean_correct = row["yes"] == held[case_id]["yes"]
        optimal_path = valid and cost == held[case_id]["optimal_cost"]
        results[case_id, run] = (
            boolean_correct,
            bool(optimal_path),
            boolean_correct and optimal_path,
            bool(valid),
        )
    assert len(results) == len(held) * len(roster)
    groups = collections.defaultdict(list)
    for case_id, item in held.items():
        groups[item["root"]].append(case_id)
    assert all(len(ids) == 2 for ids in groups.values())
    counts = collections.defaultdict(collections.Counter)
    families = collections.defaultdict(collections.Counter)
    for case_id, item in held.items():
        for run in roster:
            boolean, path, joint, valid = results[case_id, run]
            for table, key in (
                (counts, (item["split"], *run)),
                (families, (item["split"], item["family"], item["depth"], *run)),
            ):
                table[key].update(
                    {
                        "cases": 1,
                        "boolean_correct": boolean,
                        "optimal_witness": path,
                        "joint_correct": joint,
                        "valid_path": valid,
                    }
                )
    for ids in groups.values():
        item = held[ids[0]]
        for run in roster:
            left, right = (results[case_id, run] for case_id in ids)
            for table, key in (
                (counts, (item["split"], *run)),
                (families, (item["split"], item["family"], item["depth"], *run)),
            ):
                table[key].update(
                    {
                        "pairs": 1,
                        "both_boolean_correct": left[0] and right[0],
                        "both_joint_correct": left[2] and right[2],
                    }
                )

    def rows(table):
        return [
            {"key": list(key), **dict(value)} for key, value in sorted(table.items())
        ]

    print(
        json.dumps(
            {
                "schema": "violet/x20-feedback-score/v1",
                "predictions_sha256": sha(raw),
                "manifest_sha256": sha(manifest_raw),
                "prediction_rows": len(results),
                "per_split": rows(counts),
                "per_family": rows(families),
            },
            sort_keys=True,
            indent=2,
        )
    )


if __name__ == "__main__":
    if len(sys.argv) != 4 or sys.argv[1] not in ("prepare", "grade"):
        raise SystemExit(
            "usage: custody.py prepare GEN_DIR NEW_ROOT | grade ROOT PREDICTIONS"
        )
    {"prepare": prepare, "grade": grade}[sys.argv[1]](sys.argv[2], sys.argv[3])
