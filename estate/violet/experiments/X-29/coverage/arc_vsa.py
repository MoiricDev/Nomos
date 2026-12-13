#!/usr/bin/env python3
"""Run the released ARC-VSA solver on eight pinned public ARC evaluation tasks."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import time

VSA = "c031a9c6b4885ab03b28fbfdcd97b6b3693df564"
SSP = "4d9b333f987d4ddd50668ade1f4027d50adeee6a"
SSP_MODULE = "vsagym/spaces/sspspace.py"
TRM = "c01103738605ba39d1430519b1ee0c62f4c707f8"
RUNTIME = Path("/data/violet/composite-v1/proposals/upstream")
DATA = Path("/data/violet/public-models/implementations/SamsungSAILMontreal/TinyRecursiveModels") / TRM / "kaggle/combined"
SPLITS = {
    "arc1": ("arc-agi_evaluation", "2b05f8f7d33b73fdbefd69914c399e9409d1949c7f16aabc78e677443a64b208",
             "629622b0eecf42c6cb4da628955ef76ec43214f0d00081f8cf63082ade496c52"),
    "arc2": ("arc-agi_evaluation2", "e7c62a4bd211867c6b538f66b8013b81f299663c82ca062f49a52bf439d6e4e8",
             "84be4f4f39b79e82c36d565fc878830988b094917f052ee7069aef30b33ca8f1"),
}


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def save(path, data):
    with path.open("x") as stream:
        json.dump(data, stream, indent=2)
        stream.write("\n")


def git_tree_digests(tree_path, source_root, files, revision):
    tree = json.loads(tree_path.read_text())
    assert tree["sha"] == revision and not tree["truncated"]
    pins = {entry["path"]: entry["sha"] for entry in tree["tree"] if entry["type"] == "blob"}
    result = {}
    for path in sorted(files):
        name = str(path.relative_to(source_root))
        contents = path.read_bytes()
        assert hashlib.sha1(f"blob {len(contents)}\0".encode() + contents).hexdigest() == pins[name], name
        result[name] = hashlib.sha256(contents).hexdigest()
    assert result
    return result


def fixture(output):
    tasks = []
    for split, (prefix, challenge_pin, solution_pin) in SPLITS.items():
        challenge_file = DATA / f"{prefix}_challenges.json"
        solution_file = DATA / f"{prefix}_solutions.json"
        assert digest(challenge_file) == challenge_pin and digest(solution_file) == solution_pin
        source = json.loads(challenge_file.read_text())
        answers = json.loads(solution_file.read_text())
        assert len(source) == {"arc1": 400, "arc2": 120}[split] and set(source) == set(answers)
        task_ids = sorted(source, key=lambda key: hashlib.sha256(f"violet-x29-vsa-v1/{split}/{key}".encode()).digest())[:4]
        for key in task_ids:
            task = source[key]
            assert len(task["test"]) == len(answers[key]) and all(set(query) == {"input"} for query in task["test"])
            case = output / f"{split}-{key}.json"
            save(case, task)
            tasks.append((split, key, case, answers[key]))
    return tasks


def candidate():
    import numpy as np
    import sspspace
    import torch

    conjugate_phases = sspspace.conjsym

    def with_nyquist(positive, even=False):
        phases = conjugate_phases(positive)
        if even:
            phases = np.insert(phases, len(positive) + 1, 0.0, axis=0)
        return phases

    # The dependency ignores its `even` argument. Preserve all sampled phases
    # and insert the unpaired zero-phase Nyquist bin for even-width real SSPs.
    sspspace.conjsym = with_nyquist
    from objobj_solver import ObjObjSolver
    from vsa import N_DIMENSIONS, SSP_SPACE

    left = [1.0, 2.0]
    right = [2.0, -3.0]
    x, y = SSP_SPACE.encode(left), SSP_SPACE.encode(right)
    assert x.shape[-1] == N_DIMENSIONS == 4096
    assert np.allclose(SSP_SPACE.bind(x, y), SSP_SPACE.encode([3.0, -1.0]), atol=1e-12)
    assert np.allclose(SSP_SPACE.bind(x, SSP_SPACE.invert(x)), SSP_SPACE.identity(), atol=1e-12)
    torch.set_num_threads(2)
    task = json.loads(Path("/case.json").read_text())
    for query in task["test"]:
        query["output"] = [[0]]

    class ExportSolver(ObjObjSolver):
        def print_results(self, train_gen_out_grids, test_gen_out_grids):
            predictions = [[[grid.get_pixel(row, col) for col in range(grid.get_n_cols())]
                            for row in range(grid.get_n_rows())] for grid in test_gen_out_grids]
            save(Path("/outputs/prediction.json"), predictions)
            return 0, 0

    ExportSolver(task).solve_task()


def command(inputs, case, destination):
    mounts = [
        ("/usr/lib64", "/lib64"),
        (RUNTIME / "python/cpython-3.12-linux-x86_64-gnu", "/runtime"),
        (RUNTIME / "venv/lib/python3.12/site-packages", "/torch-packages"),
        (inputs / "vsa-py312/lib/python3.12/site-packages", "/vsa-packages"),
        (inputs / "vsa-gym" / SSP_MODULE, "/ssp/sspspace.py"),
        (inputs / "vsa-c031/src", "/upstream"),
        (Path(__file__).resolve(), "/runner.py"),
        (case, "/case.json"),
    ]
    args = ["/usr/bin/bwrap", "--unshare-all", "--unshare-user", "--disable-userns",
            "--die-with-parent", "--new-session", "--clearenv", "--cap-drop", "ALL",
            "--dev", "/dev", "--size", str(32 * 1024 * 1024), "--tmpfs", "/tmp",
            "--setenv", "HOME", "/tmp", "--setenv", "CUDA_VISIBLE_DEVICES", "",
            "--setenv", "MPLBACKEND", "Agg", "--setenv", "OMP_NUM_THREADS", "2",
            "--setenv", "OPENBLAS_NUM_THREADS", "2", "--setenv", "MKL_NUM_THREADS", "2",
            "--setenv", "PYTHONPATH", "/vsa-packages:/torch-packages:/ssp:/upstream"]
    for local, remote in mounts:
        args += ["--ro-bind", str(local), remote]
    return args + ["--bind", str(destination), "/outputs", "--remount-ro", "/", "--chdir", "/tmp",
                   "--", "/runtime/bin/python3.12", "-Bs", "/runner.py", "candidate"]


def run(inputs, output):
    output.mkdir(mode=0o700)
    vsa_root = inputs / "vsa-c031"
    ssp_root = inputs / "vsa-gym"
    staged = {
        "vsa_revision": VSA, "ssp_revision": SSP, "task_snapshot": TRM, "task_pins": SPLITS,
        "vsa_sources": git_tree_digests(inputs / "vsa-tree.json", vsa_root, (vsa_root / "src").glob("*.py"), VSA),
        "ssp_sources": git_tree_digests(inputs / "vsa-gym-tree.json", ssp_root, (ssp_root / SSP_MODULE,), SSP),
        "runner_sha256": digest(Path(__file__)),
        "vsa_dependencies": sorted(path.name for path in (inputs / "vsa-py312/lib/python3.12/site-packages").glob("*.dist-info")),
        "torch_dependencies": sorted(path.name for path in (RUNTIME / "venv/lib/python3.12/site-packages").glob("torch-*.dist-info")),
    }
    assert len(staged["vsa_sources"]) == 9
    tasks = fixture(output)
    commands = []
    for split, key, case, _ in tasks:
        directory = output / f"{split}-{key}"
        directory.mkdir(mode=0o700)
        commands.append(command(inputs, case, directory))
    staged["case_sha256"] = {case.name: digest(case) for _, _, case, _ in tasks}
    staged["commands"] = commands
    save(output / "inputs.json", staged)
    rows = []
    for (split, key, case, truth), args in zip(tasks, commands, strict=True):
        directory = output / f"{split}-{key}"
        started = time.perf_counter()
        with (directory / "run.log").open("xb") as log:
            result = subprocess.run(["/usr/bin/timeout", "--kill-after=2", "90", *args],
                                    stdin=subprocess.DEVNULL, stdout=log, stderr=subprocess.STDOUT, env={})
        prediction_file = directory / "prediction.json"
        if result.returncode == 0 and prediction_file.exists():
            prediction_digest = digest(prediction_file)
            prediction = json.loads(prediction_file.read_text())
            if len(prediction) != len(truth):
                raise ValueError(f"wrong prediction count for {key}")
        else:
            prediction_digest = None
            prediction = [None] * len(truth)
        identity = [query["input"] for query in json.loads(case.read_text())["test"]]
        rows.append({"split": split, "id": key, "native_exit": result.returncode,
                     "seconds": time.perf_counter() - started, "prediction_sha256": prediction_digest,
                     "native_query_exact": [pred == expected for pred, expected in zip(prediction, truth, strict=True)],
                     "identity_query_exact": [pred == expected for pred, expected in zip(identity, truth, strict=True)]})
    summary = {}
    for split in SPLITS:
        summary[split] = {}
        selected = [row for row in rows if row["split"] == split]
        for arm in ("native", "identity"):
            results = [row[f"{arm}_query_exact"] for row in selected]
            summary[split][arm] = {"exact_tasks": sum(map(all, results)), "tasks": len(results),
                                   "exact_queries": sum(sum(result) for result in results),
                                   "queries": sum(map(len, results))}
    save(output / "result.json", {"summary": summary, "rows": rows})


def main():
    if sys.argv[1:] == ["candidate"]:
        candidate()
        return
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("inputs", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    run(args.inputs, args.output)


if __name__ == "__main__":
    main()
