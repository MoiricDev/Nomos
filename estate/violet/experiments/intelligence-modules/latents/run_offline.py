"""Expose only reviewed adapter files, published model artifacts and standard input."""
import argparse
from pathlib import Path
import subprocess
import sys

REGISTRY = Path("/data/violet/public-models")
PYTHON = Path("/data/violet/composite-v1/proposals/upstream/python/cpython-3.12.16-linux-x86_64-gnu")
PACKAGES = Path("/data/violet/composite-v1/proposals/upstream/venv/lib/python3.12/site-packages")
EXTRAS = REGISTRY / "module-survey-01/latents/runtime"
HERE = Path(__file__).resolve().parent
MODELS = {
    "gpt2": "607a30d783dfa663caf39e06633721c8d4cfcd7e",
    "coconut-prontoqa": "4ec759a9f9b8a8e7e1a8d1e3e2d43eef969ac83f",
    "codi-gpt2": "fd641b3d3edc59e4f534b55588e906588c9e36bb",
    "lewm-pusht": "22b330c28c27ead4bfd1888615af1340e3fe9052",
}
COCONUT = (
    "connordilgren/are-lrms-easily-interpretable/3c0c004e2cec09bdb26861c4fe5e39d2b0278cfe"
    "/src_coconut_multimode/coconut.py"
)
CODI = "zhenyi4/CODI/2c2314662c63e9f482ebc46614ffe9af17a241e5/src/model.py"
LEWM = "lucas-maes/le-wm/8edfeb336732b5f3ce7b8b210d0ba370a09e2cac"


def weights(name):
    return REGISTRY / "baselines" / name / MODELS[name]


def mount_extra(name):
    return [(source, "/extra/" + source.name) for source in sorted(EXTRAS.glob(name + "*"))]


def sandbox(command, mounts):
    mounts.append((HERE / "stage_trace.py", "/adapter/stage_trace.py"))
    argv = [
        "/usr/bin/bwrap", "--unshare-all", "--unshare-user", "--disable-userns",
        "--new-session", "--die-with-parent", "--clearenv", "--cap-drop", "ALL",
        "--setenv", "LANG", "C.UTF-8", "--setenv", "HOME", "/tmp",
        "--setenv", "PYTHONPATH", "/adapter:/extra:/packages",
        "--setenv", "HF_HUB_OFFLINE", "1", "--setenv", "TRANSFORMERS_OFFLINE", "1",
        "--setenv", "TOKENIZERS_PARALLELISM", "false", "--setenv", "OMP_NUM_THREADS", "4",
        "--setenv", "OPENBLAS_NUM_THREADS", "4",
        "--proc", "/proc", "--dev", "/dev", "--size", "67108864", "--tmpfs", "/tmp",
    ]
    for host, guest in [(Path("/usr/lib64"), "/lib64"), (PYTHON, "/python"),
                        (PACKAGES, "/packages"), *mounts]:
        argv.extend(("--ro-bind", str(host), guest))
    argv += ["--remount-ro", "/", "--chdir", "/tmp", "--", "/python/bin/python3.12", "-B", *command]
    return subprocess.run(argv, env={}, stdin=sys.stdin, timeout=900, check=False).returncode


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("task", choices=("prontoqa_boolean", "gsm8k_numeric", "pusht_next_embedding"))
    parser.add_argument("mode", choices=("native", "zero", "direct", "gpt2", "persist", "shuffled", "encode"))
    parser.add_argument("--max-new-tokens", default=256, type=int)
    parser.add_argument("--trace", action="store_true")
    args = parser.parse_args()
    trace = ["--trace"] if args.trace else []

    if args.task == "pusht_next_embedding":
        if args.mode not in {"native", "persist", "shuffled", "encode"}:
            parser.error("unsupported PushT mode")
        mounts = [(HERE / "infer_pusht.py", "/adapter/infer_pusht.py"),
                  (weights("lewm-pusht") / "weights.pt", "/weights"),
                  (weights("lewm-pusht") / "config.json", "/config.json"),
                  (REGISTRY / "implementations" / LEWM / "module.py", "/adapter/lewm_module.py"),
                  (REGISTRY / "implementations" / LEWM / "jepa.py", "/adapter/lewm_jepa.py")]
        mounts += ((REGISTRY / "runtime/cram-extras/einops", "/extra/einops"),)
        mounts += mount_extra("PIL") + mount_extra("pillow")
        return sandbox(["/adapter/infer_pusht.py", args.mode, *trace], mounts)
    if args.mode not in {"native", "zero", "direct", "gpt2"}:
        parser.error("unsupported text mode")

    mounts = [(HERE / "infer_text.py", "/adapter/infer_text.py"), (weights("gpt2"), "/gpt2")]
    if args.mode != "gpt2":
        if args.task == "prontoqa_boolean":
            mounts += [(weights("coconut-prontoqa") / "checkpoint_37", "/weights"),
                       (REGISTRY / "implementations" / COCONUT, "/adapter/coconut.py")]
        else:
            mounts += [(weights("codi-gpt2") / "pytorch_model.bin", "/weights"),
                       (REGISTRY / "implementations" / CODI, "/adapter/model.py")]
            for package in ("accelerate", "peft", "psutil"):
                mounts += mount_extra(package)
    return sandbox(["/adapter/infer_text.py", args.task, args.mode,
                    "--max-new-tokens", str(args.max_new_tokens), *trace], mounts)


if __name__ == "__main__":
    sys.exit(main())
