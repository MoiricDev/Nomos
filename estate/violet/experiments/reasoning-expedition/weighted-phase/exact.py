"""Time a separate bounded Z3 MaxSAT reference on the same signed cuts."""
from argparse import ArgumentParser
import json
from pathlib import Path
import re
import subprocess
from time import monotonic_ns

from run import HERE, offline, pin, score_graph, wire


CAP_NS = 1_000_000_000
SOLVER_MS = 900
Z3 = Path("/usr/bin/z3")
LIBRARIES = ("libstdc++.so.6", "libgmp.so.10")


def instance(n, edges):
    variables = [f"v{i}" for i in range(n)]
    lines = [f"(set-option :timeout {SOLVER_MS})", "(set-option :produce-models true)",
             "(set-option :opt.maxsat_engine maxres)"]
    lines.extend(f"(declare-const {x} Bool)" for x in variables)
    lines.append("(assert (not v0))")
    for u, v, weight in edges:
        if weight:
            preference = "xor" if weight > 0 else "="
            lines.append(f"(assert-soft ({preference} v{u-1} v{v-1}) :weight 1)")
    lines.extend(["(check-sat)", "(get-objectives)", f"(get-value ({' '.join(variables)}))"])
    return ("\n".join(lines) + "\n").encode()


def timed_exact(argv, graph_path, meta):
    started = monotonic_ns()
    data = pin(graph_path, meta["sha256"], 64 * 1024)
    n, edges = score_graph(data, meta)
    problem = instance(n, edges)
    result = None
    try:
        result = subprocess.run(argv, input=problem, capture_output=True, env={},
                                timeout=max(0.001, (CAP_NS - (monotonic_ns() - started)) / 1e9))
    except subprocess.TimeoutExpired:
        return {"status": "deadline", "assignment": None, "score": None, "elapsed_ns": monotonic_ns()-started}
    raw = result.stdout.decode("utf-8")
    fields = re.findall(r"\(v([0-9]+) (true|false)\)", raw)
    labels = {int(i): int(value == "true") for i, value in fields}
    assignment = score = None
    if len(fields) == n and set(labels) == set(range(n)):
        assignment = [labels[i] for i in range(n)]
        score = sum(weight for u, v, weight in edges if assignment[u-1] != assignment[v-1])
    status = raw.splitlines()[0] if raw else "no_output"
    if status not in ("sat", "unknown", "unsat"):
        status = "execution_error"
    return {"status": status, "assignment": assignment, "score": score,
            "elapsed_ns": monotonic_ns() - started, "stdout": raw,
            "exit_code": result.returncode, "stderr": result.stderr.decode("utf-8")}


def run(root, protocol_sha, solver_sha):
    protocol = json.loads(pin(HERE / "protocol.json", protocol_sha, 16 * 1024))
    custody = root / "custody"
    graph_sha = protocol["stages"]["evaluate"]["graph_list_sha256"]
    graphs = json.loads(pin(custody / "evaluate-graph-list.json", graph_sha, 16 * 1024))
    pin(Z3, solver_sha, 64 * 1024 * 1024)
    extras = [(Path("/usr/lib64") / lib, "/lib64/" + lib) for lib in LIBRARIES]
    argv = offline.sandbox_argv(["/input/z3", "-in", "-smt2"],
                                [(Z3, "/input/z3"), *extras], dev_null=True)
    rows = {name: timed_exact(argv, custody / "evaluate" / name, meta) for name, meta in sorted(graphs.items())}
    receipt = {"schema": "violet-dense-signed-cut-exact-v1", "protocol_sha256": protocol_sha,
               "graph_list_sha256": graph_sha, "solver_sha256": solver_sha,
               "solver_version": subprocess.check_output([Z3, "--version"], text=True).strip(),
               "runtime_sha256": {target: offline.digest(source.read_bytes()) for source, target in extras},
               "deadline_ns": CAP_NS, "solver_timeout_ms": SOLVER_MS, "rows": rows}
    offline.write_new(root / "exact.json", wire(receipt))
    print(wire({"status_counts": {name: sum(row["status"] == name for row in rows.values())
                                  for name in sorted({row["status"] for row in rows.values()})},
                "complete_assignments": sum(row["assignment"] is not None for row in rows.values())}).decode(),
          end="")


if __name__ == "__main__":
    args = ArgumentParser(description=__doc__)
    args.add_argument("root", type=Path)
    args.add_argument("protocol_sha")
    args.add_argument("solver_sha")
    a = args.parse_args()
    run(a.root, a.protocol_sha, a.solver_sha)
