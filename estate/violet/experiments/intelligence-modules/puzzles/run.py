"""Run one native adapter in an offline bubblewrap sandbox and freeze its output."""
import argparse
import hashlib
import json
from pathlib import Path
import resource
import subprocess
from tempfile import TemporaryFile

HERE = Path(__file__).resolve().parent
REGISTRY = Path("/data/violet/public-models")
UPSTREAM = Path("/data/violet/composite-v1/proposals/upstream")
PYTHON = UPSTREAM / "python/cpython-3.12.16-linux-x86_64-gnu"
PACKAGES = UPSTREAM / "venv/lib/python3.12/site-packages"
SCRATCH = REGISTRY / "module-survey-01/puzzles"
LIBRARIES = ("ld-linux-x86-64.so.2", "libc.so.6", "libm.so.6", "libdl.so.2",
             "libpthread.so.0", "librt.so.1", "libutil.so.1", "libgcc_s.so.1", "libstdc++.so.6",
             "libcrypt.so.2", "libz.so.1", "libffi.so.8")
SOURCE = {
    "cram": ("Prefrontal-AI/CRAM", "62bbe830c7d6f87f2ba18f30a28039258b986454"),
    "ebr": ("wwillchen/ebr", "5036bda850a3db12f0db381935d1a4cbbfda9c30"),
    "trm": ("SamsungSAILMontreal/TinyRecursiveModels", "c01103738605ba39d1430519b1ee0c62f4c707f8"),
    "hrm": ("sapientinc/HRM", "ac15626f8db096a63c775b84c9dc868776a6feda"),
}
BUNDLE = {
    "cram": "cram/62bbe830c7d6f87f2ba18f30a28039258b986454",
    "ebr": "ebr/da0172a51409281079094bb5f6d19b5bdc1c44bb",
    "trm": "trm/26c3f66aa6554991e8f35f1950b54cd7d84874d0",
    "hrm": "hrm-maze/0091ad91ff3f32b3562a5ac25a9bd06ad9154b2e",
}
WEIGHTS = {
    ("cram", "sudoku"): "checkpoints/sudoku-extreme/seed0/model.pt",
    ("cram", "graph"): "checkpoints/graph-coloring-8/model/model.npz",
    ("cram", "maze_unique"): "checkpoints/maze-unique/seed0/model.pt",
    ("ebr", "sudoku"): "sudoku-extreme/sudoku.pth",
    ("ebr", "graph"): "graph-coloring/gc8.pth",
    ("ebr", "maze_hard"): "maze-hard/maze.pth",
    ("trm", "sudoku"): "TRM-MLP-Sudoku-Extreme.pt",
    ("trm", "pencil"): "TRM-Att-PPBench.pt",
    ("hrm", "maze_hard"): "checkpoint",
}
LIMIT = 1024 * 1024


def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def write_frozen(path, data):
    with path.open("xb") as stream:
        stream.write(data)
    path.chmod(0o400)


def limit_output():
    resource.setrlimit(resource.RLIMIT_FSIZE, (LIMIT, LIMIT))
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))


def upstream_modules(engine, task):
    if engine == "cram":
        if task == "sudoku":
            return ("experiments/sudoku.py", "cram/cram_sudoku.py", "cram/cram_sudoku_search.py")
        if task == "graph":
            return ("cram/cram_graph_coloring.py", "cram/graph_coloring_data.py")
        return ("cram/cram_maze.py", "cram/maze_unique.py")
    if engine == "ebr":
        return ("models", "utils/config.py", "utils/checkpoint.py", "utils/runtime.py",
                "evaluators/common.py", "dataset/common.py")
    if engine == "trm":
        return ("models/recursive_reasoning/trm.py", "models/layers.py", "models/common.py",
                "models/sparse_embedding.py")
    return ("models/hrm/hrm_act_v1.py", "models/layers.py", "models/common.py",
            "models/sparse_embedding.py")


def sandbox(engine, task, depth, source):
    weights = REGISTRY / "baselines" / BUNDLE[engine] / WEIGHTS[engine, task]
    mounts = [(Path("/usr/lib64") / lib, "/lib64/" + lib) for lib in LIBRARIES]
    mounts += [(PYTHON, "/python"), (PACKAGES, "/site"), (SCRATCH / "dependencies", "/extra"),
               (REGISTRY / "runtime/cram-extras", "/einops"), (weights, "/weights/checkpoint"),
               (HERE / "native.py", "/adapter/native.py"), (HERE / "maze_codec.py", "/adapter/maze_codec.py")]
    for name in upstream_modules(engine, task):
        mounts.append((source / name, "/source/" + name))
    if engine in {"hrm", "trm"}:
        cfg = weights.with_name("all_config.yaml") if engine == "hrm" else weights.with_suffix(".yaml")
        mounts.append((cfg, "/weights/config.yaml"))
    if engine == "hrm":
        mounts.append((HERE / "flash_attn_interface.py", "/adapter/flash_attn_interface.py"))

    argv = ["/usr/bin/bwrap", "--unshare-all", "--unshare-user", "--disable-userns",
            "--new-session", "--die-with-parent", "--cap-drop", "ALL", "--clearenv",
            "--setenv", "LANG", "C.UTF-8", "--setenv", "PYTHONPATH", "/source:/site:/einops:/extra",
            "--setenv", "OMP_NUM_THREADS", "1", "--setenv", "OPENBLAS_NUM_THREADS", "1",
            "--setenv", "MKL_NUM_THREADS", "1", "--setenv", "HF_HUB_OFFLINE", "1",
            "--setenv", "TMPDIR", "/tmp", "--dev-bind", "/dev/null", "/dev/null",
            "--dev-bind", "/dev/urandom", "/dev/urandom",
            "--size", str(LIMIT), "--tmpfs", "/tmp"]
    for origin, target in mounts:
        argv.extend(("--ro-bind", str(origin), target))
    argv += ["--remount-ro", "/", "--chdir", "/tmp", "--",
             "/python/bin/python3.12", "-B", "/adapter/native.py", engine, task, str(depth)]
    # Recursively hash the small staged model-code tree. Runtime distributions are
    # identified by their staged versions, separately from the checkpoint and inputs.
    selected = {}
    for origin, target in mounts:
        if target.startswith(("/adapter/", "/weights/", "/source/")):
            if origin.is_file():
                selected[target] = sha(origin)
            else:
                for child in sorted(origin.rglob("*.py")):
                    selected[target + "/" + str(child.relative_to(origin))] = sha(child)
    return argv, selected


def run(engine, task, depth, cases, out, source_revision):
    repo, implementation_revision = SOURCE[engine]
    source = REGISTRY / "implementations" / repo / implementation_revision
    command, hashes = sandbox(engine, task, depth, source)
    expected = [json.loads(line)["id"] for line in cases.read_text().splitlines()]
    with cases.open("rb") as stdin, TemporaryFile() as stdout, TemporaryFile() as stderr:
        try:
            status = subprocess.run(command, stdin=stdin, stdout=stdout, stderr=stderr,
                                    preexec_fn=limit_output, timeout=240, env={}).returncode
        except subprocess.TimeoutExpired:
            status = 124
        stdout.seek(0)
        stderr.seek(0)
        predictions = stdout.read(LIMIT)
        diagnostics = stderr.read(LIMIT)
    write_frozen(out.with_suffix(".stderr"), diagnostics)
    record = {
        "engine": engine, "task": task, "depth": depth, "source_revision": source_revision,
        "implementation_revision": implementation_revision, "cases_sha256": sha(cases),
        "stderr_sha256": sha(out.with_suffix(".stderr")), "runner_sha256": sha(Path(__file__)),
        "checkpoint_revision": BUNDLE[engine].split("/")[-1], "artifact_sha256": hashes,
        "candidate_exit": status, "case_count": len(expected),
    }
    if status == 0:
        rows = [json.loads(line) for line in predictions.splitlines()]
        if [row["id"] for row in rows] != expected or any(set(row) != {"id", "prediction"} for row in rows):
            raise ValueError("prediction framing or ID coverage mismatch")
        write_frozen(out.with_suffix(".jsonl"), predictions)
        record["predictions_sha256"] = sha(out.with_suffix(".jsonl"))
    write_frozen(out.with_suffix(".run.json"), (json.dumps(record, indent=2) + "\n").encode())
    if status:
        print(diagnostics.decode(errors="replace"))
    return status


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("engine")
    cli.add_argument("task")
    cli.add_argument("depth", type=int)
    cli.add_argument("cases", type=Path)
    cli.add_argument("out", type=Path)
    cli.add_argument("source_revision")
    args = cli.parse_args()
    raise SystemExit(run(args.engine, args.task, args.depth, args.cases, args.out, args.source_revision))
