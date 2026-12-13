"""Run a single sealed original V-JEPA SSv2 clip pair under offline isolation."""

from argparse import ArgumentParser
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryFile
from time import monotonic_ns

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(HERE.parent / "visual-control"))
from launch import LIBS, PILLOW, RUNTIME, digest, sandbox_argv, write_new


RELEASE = "51c59d518fc63c08464af6de585f78ac0c7ed4d5"
BACKBONE_BYTES = 5143105394
PROBE_BYTES = 144930283
MAX_RESPONSE = 128 * 1024
IDS = [f"clip-{i:02}" for i in range(4)]
MODES = {"ordered", "frame_7_repeated"}


def bind(here, revision):
    for source in (HERE / "run.py", HERE / "predict.py",
                   HERE.parent / "visual-control/launch.py", ROOT / "experiments/local-benchmarks/run.py"):
        recorded = subprocess.check_output(
            ["git", "show", f"{revision}:{source.relative_to(ROOT)}"], cwd=ROOT
        )
        if source.read_bytes() != recorded:
            raise ValueError(f"candidate or harness source drift at {source.name}")
    actual = subprocess.check_output(["git", "-C", str(here), "rev-parse", "HEAD"], text=True).strip()
    if actual != RELEASE:
        raise ValueError("upstream V-JEPA study source differs from release pin")
    subprocess.run(["git", "-C", str(here), "diff", "--exit-code", "HEAD", "--", "src", "evals"],
                   check=True)


def validate_results(result, clip):
    predictions = [json.loads(line) for line in result.splitlines()]
    if len(predictions) != 2 or {r["mode"] for r in predictions} != MODES:
        raise ValueError("native candidate did not complete both frozen conditions")
    for row in predictions:
        if row["id"] != clip["id"] or row["source_video_sha256"] != clip["video_sha256"]:
            raise ValueError("native candidate used a different selected clip")
        ordered = row["mode"] == "ordered"
        groups = row["frame_indices"]
        if len(groups) != 2 or any(len(item) != 16 for item in groups):
            raise ValueError("wrong native segment layout")
        if ordered and any(item != sorted(item) for item in groups):
            raise ValueError("ordered native control changed chronological order")
        if not ordered and any(set(item) != {clip["control_frame"]} for item in groups):
            raise ValueError("repeated frame differs from the frozen source frame")
        labels = row["predicted"]
        if len(labels) != 5 or len(set(labels)) != 5 or any(type(i) is not int or not 0 <= i < 174 for i in labels):
            raise ValueError("prediction has the wrong SSv2 label shape")


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("public", type=Path)
    parser.add_argument("asset_sha256")
    parser.add_argument("projection_sha256")
    parser.add_argument("commit")
    parser.add_argument("index", type=int, choices=range(4))
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    assets = args.archive / "assets"
    upstream = assets / "release"
    bind(upstream, args.commit)
    manifest = args.archive / "asset-manifest.json"
    projection = args.archive / "clips.json"
    if digest(manifest) != args.asset_sha256 or digest(projection) != args.projection_sha256:
        raise ValueError("asset or clip plan differs from its frozen hash")
    bindings = json.loads(manifest.read_bytes())
    if bindings["upstream_revision"] != RELEASE:
        raise ValueError("upstream architecture pin differs")
    rows = json.loads(projection.read_bytes())
    if [row["id"] for row in rows] != IDS:
        raise ValueError("the four source clips must retain their fixed order")
    clip = rows[args.index]
    original = args.public / "dev/originals" / f'{clip["id"]}.webm'
    if digest(original) != clip["video_sha256"]:
        raise ValueError("original clip file differs from its frozen hash")
    for name, size in (("backbone.pth.tar", BACKBONE_BYTES), ("probe.pth.tar", PROBE_BYTES)):
        item = assets / name
        if item.stat().st_size != size or digest(item) != bindings["checkpoints"][name]["sha256"]:
            raise ValueError("checkpoint differs from its frozen content")
    wheel_dir = assets / "wheels"
    for wheel in bindings["wheels"]:
        if digest(wheel_dir / wheel["file"]) != wheel["sha256"]:
            raise ValueError("dependency wheel differs from its publisher hash")
    torchvision = args.public / "runtime/torchvision"
    tv_wheel = torchvision.parent / "torchvision-0.23.0+cpu-cp312-cp312-manylinux_2_28_x86_64.whl"
    if digest(tv_wheel) != bindings["torchvision_sha256"]:
        raise ValueError("torchvision CPU wheel differs from the previous pinned runtime")
    args.output.mkdir(mode=0o700)
    mounts = [
        (RUNTIME / "python/cpython-3.12-linux-x86_64-gnu", "/runtime/python"),
        (RUNTIME / "venv/lib/python3.12/site-packages", "/runtime/packages"),
        (torchvision, "/runtime/torchvision"),
        (assets / "dependencies", "/runtime/dependencies"),
        (upstream / "src", "/upstream/src"),
        (upstream / "evals", "/upstream/evals"),
        (HERE / "predict.py", "/candidate/predict.py"),
        (projection, "/input/clips.json"),
        (original, f'/input/{clip["id"]}.webm'),
    ]
    mounts.extend((PILLOW / name, f"/runtime/pillow/{name}")
                  for name in ("PIL", "pillow.libs", "pillow-12.2.0.dist-info"))
    mounts.extend((assets / name, f"/checkpoint/{name}")
                  for name in ("backbone.pth.tar", "probe.pth.tar"))
    mounts.extend((Path("/usr/lib64") / name, f"/lib64/{name}") for name in LIBS)
    env = {
        "PYTHONPATH": "/upstream:/runtime/dependencies:/runtime/torchvision:/runtime/packages:/runtime/pillow",
        "PATH": "/runtime/python/bin",
        "HOME": "/out",
        "PYTHONNOUSERSITE": "1",
        "CUDA_VISIBLE_DEVICES": "",
        "OMP_NUM_THREADS": "4",
        "MKL_NUM_THREADS": "4",
        "OPENBLAS_NUM_THREADS": "1",
    }
    command = ["/runtime/python/bin/python3.12", "-B", "-s", "/candidate/predict.py", str(args.index)]
    sandbox = sandbox_argv(command, mounts, environment=env, dev_null=True)
    sandbox[1:1] = ["--dev-bind", "/dev/urandom", "/dev/urandom"]
    start = monotonic_ns()
    with TemporaryFile() as stdout, TemporaryFile() as stderr:
        try:
            status = subprocess.run(sandbox, env={}, stdout=stdout, stderr=stderr, timeout=230).returncode
        except subprocess.TimeoutExpired:
            status = 124
        elapsed = monotonic_ns() - start
        stdout.seek(0)
        stderr.seek(0)
        output = stdout.read(MAX_RESPONSE + 1)
        diagnostic = stderr.read(MAX_RESPONSE)
    write_new(args.output / "stdout.jsonl", output)
    write_new(args.output / "stderr.log", diagnostic)
    failure = None
    if len(output) > MAX_RESPONSE:
        status = 90
    if status == 0:
        try:
            validate_results(output, clip)
        except (KeyError, TypeError, ValueError) as error:
            status, failure = 91, str(error)
    evidence = {
        "candidate_revision": args.commit, "publisher_revision": RELEASE,
        "asset_manifest_sha256": args.asset_sha256, "projection_sha256": args.projection_sha256,
        "clip_id": clip["id"], "source_video_sha256": clip["video_sha256"],
        "sandbox_elapsed_ns": elapsed, "candidate_exit": status, "admission_error": failure,
    }
    if status == 0:
        predictions = args.output / "predictions.jsonl"
        write_new(predictions, output)
        evidence["prediction_sha256"] = digest(predictions)
    write_new(args.output / "receipt.json", (json.dumps(evidence, indent=2) + "\n").encode())
    if status:
        sys.stderr.write(diagnostic.decode(errors="replace"))
    return status


if __name__ == "__main__":
    raise SystemExit(main())
