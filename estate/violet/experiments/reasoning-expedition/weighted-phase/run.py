"""Run one stage with only the exact graph mounted for each candidate."""
from argparse import ArgumentParser
from importlib.util import module_from_spec, spec_from_file_location
import json
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryFile
from time import monotonic_ns


HERE = Path(__file__).resolve().parent
spec = spec_from_file_location("violet_offline", HERE.parents[1] / "local-benchmarks/run.py")
offline = module_from_spec(spec)
spec.loader.exec_module(offline)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def wire(value):
    return (json.dumps(value, sort_keys=True, separators=(",", ":")) + "\n").encode()


def pin(path, sha, limit):
    data = offline.safe_read(path, limit)
    require(offline.digest(data) == sha, f"content identity mismatch for {path.name}")
    return data


def source_identity():
    repo = HERE.parents[2]
    revision = subprocess.check_output(["git", "-C", repo, "rev-parse", "HEAD"], text=True).strip()
    paths = [HERE / name for name in ("run.py", "protocol.json", "src/main.rs", "src/solvers.rs",
                                    "Cargo.toml", "Cargo.lock", "rust-toolchain.toml")]
    paths.append(Path(spec.origin))
    files = {}
    for path in paths:
        name = path.relative_to(repo).as_posix()
        sealed = subprocess.check_output(["git", "-C", repo, "show", f"{revision}:{name}"])
        raw = offline.safe_read(path, 1024 * 1024)
        require(raw == sealed, f"uncommitted source: {name}")
        files[name] = offline.digest(raw)
    return {"revision": revision, "files_sha256": files}


def score_graph(raw, meta):
    lines = raw.decode("ascii").splitlines()
    n, edge_count = map(int, lines[0].split())
    edges = [tuple(map(int, line.split())) for line in lines[1:]]
    require((n, edge_count) == (meta["vertices"], meta["edges"]) and len(edges) == edge_count,
            "graph header differs from custody manifest")
    require(all(1 <= u <= n and 1 <= v <= n and u != v and w in (-1, 0, 1) for u, v, w in edges)
            and len({tuple(sorted((u, v))) for u, v, _ in edges}) == edge_count, "invalid graph edges")
    return n, edges


def confinement():
    offline.limits(False)


def trial(binary, source, graph, args, deadline_ns):
    command = ["/input/solver", "/input/graph", *map(str, args)]
    argv = offline.sandbox_argv(command, [(binary, "/input/solver"), (source, "/input/graph")])
    with TemporaryFile() as log:
        started = monotonic_ns()
        result = subprocess.run(argv, stdin=subprocess.DEVNULL, stdout=log, stderr=subprocess.PIPE,
                                env={}, timeout=deadline_ns / 1e9 + 0.15, preexec_fn=confinement)
        log.seek(0)
        raw = log.read(4097)
    if result.returncode or len(raw) > 4096:
        raise ValueError(f"bounded candidate failed: {result.returncode} {result.stderr[:1000]!r}")
    response = json.loads(raw)
    n, edges = graph
    require(set(response) == {"assignment", "score", "steps", "elapsed_ns"}, "invalid reply fields")
    bits = response["assignment"]
    require(isinstance(bits, list) and len(bits) == n and all(type(b) is int and b in (0, 1) for b in bits),
            "invalid binary assignment")
    exact = sum(w for u, v, w in edges if bits[u-1] != bits[v-1])
    require(response["score"] == exact and type(response["steps"]) is int
            and 0 <= response["steps"] <= args[-1]
            and type(response["elapsed_ns"]) is int and response["elapsed_ns"] > 0,
            "candidate score or bounded work differs from checked assignment")
    return response | {"wall_ns": monotonic_ns() - started}


def campaign(root, stage, binary, candidate_sha, protocol_sha, selection_sha):
    protocol = json.loads(pin(HERE / "protocol.json", protocol_sha, 16 * 1024))
    source = source_identity()
    config = protocol["stages"][stage]
    arms = protocol["arms"]
    custody = root / "custody"
    folder = custody / stage
    graph_list_sha = config["graph_list_sha256"]
    graphs = json.loads(pin(custody / f"{stage}-graph-list.json", graph_list_sha, 16 * 1024))
    names = [f'pm1d_{config["vertices"]}.{i}' for i in range(10)]
    require(set(graphs) == set(names) and {p.name for p in folder.iterdir()} == set(names),
            "unexpected graph roster")
    pin(binary, candidate_sha, 16 * 1024 * 1024)
    if stage == "tune":
        require(selection_sha is None, "tuning does not use selected variants")
        policies = [(arm, variant) for arm in arms for variant in protocol["variants"]]
    else:
        require(selection_sha is not None, "evaluation requires a frozen selection")
        selection = json.loads(pin(root / "selection.json", selection_sha, 4096))
        require(set(selection) == set(arms) and all(type(v) is int and v in protocol["variants"]
                                                   for v in selection.values()), "invalid selection")
        policies = [(arm, selection[arm]) for arm in arms]

    out = root / stage
    out.mkdir(mode=0o700)
    row_path = out / "rows.jsonl"
    deadline = config["deadline_ns"]
    search = deadline - protocol["search_reserve_ns"]
    row_count = overruns = 0
    with row_path.open("xb", buffering=0) as stream:
        for i, name in enumerate(names):
            meta = graphs[name]
            path = folder / name
            raw = pin(path, meta["sha256"], 64 * 1024)
            require(len(raw) == meta["bytes"] and meta["vertices"] == config["vertices"], "invalid graph size")
            graph = score_graph(raw, meta)
            for j, seed in enumerate(config["seeds"]):
                rotation = (i + j) % len(policies)
                for arm, variant in policies[rotation:] + policies[:rotation]:
                    reply = trial(binary, path, graph, (arm, variant, seed, search, protocol["step_cap"]), deadline)
                    row = reply | {"stage": stage, "graph": name, "arm": arm, "variant": variant, "seed": seed}
                    stream.write(wire(row))
                    row_count += 1
                    overruns += max(row["wall_ns"], row["elapsed_ns"]) > deadline
            pin(path, meta["sha256"], 64 * 1024)
        os.fsync(stream.fileno())
    row_path.chmod(0o400)
    pin(binary, candidate_sha, 16 * 1024 * 1024)
    receipt = {"rows_sha256": offline.digest(offline.safe_read(row_path, 1024 * 1024)),
               "stage": stage, "graph_list_sha256": graph_list_sha, "candidate_sha256": candidate_sha,
               "protocol_sha256": protocol_sha, "selection_sha256": selection_sha, "graph_count": len(graphs),
               "row_count": row_count, "deadline_ns": deadline, "overruns": overruns, "source": source}
    offline.write_new(out / "receipt.json", wire(receipt))
    print(wire(receipt).decode(), end="")


if __name__ == "__main__":
    cli = ArgumentParser(description=__doc__)
    cli.add_argument("root", type=Path)
    cli.add_argument("stage", choices=("tune", "evaluate"))
    cli.add_argument("binary", type=Path)
    cli.add_argument("candidate_sha")
    cli.add_argument("protocol_sha")
    cli.add_argument("--selection-sha")
    a = cli.parse_args()
    campaign(a.root, a.stage, a.binary, a.candidate_sha, a.protocol_sha, a.selection_sha)
