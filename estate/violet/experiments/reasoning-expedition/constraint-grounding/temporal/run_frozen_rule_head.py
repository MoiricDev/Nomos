"""Run the pinned rule-head candidate inside Violet's offline Python sandbox."""

import argparse
from pathlib import Path
import subprocess
import sys


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
sys.path.insert(0, str(ROOT / "experiments/public-models/rust-tune"))
from model_run import BASELINE_WEIGHTS, model_mounts, sandbox_argv


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("venv", "checkpoint", "train", "evaluate", "output"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--threads", required=True, type=int)
    args = parser.parse_args()
    mounts, environment, _, _ = model_mounts(args.venv, args.checkpoint, BASELINE_WEIGHTS)
    bridge = next(i for i, (_, target) in enumerate(mounts) if target == "/candidate/qwen_bridge.py")
    mounts[bridge] = (HERE / "frozen_rule_head.py", "/candidate/frozen_rule_head.py")
    mounts.extend([(args.train.resolve(strict=True), "/train.tsv"),
                   (args.evaluate.resolve(strict=True), "/evaluate.tsv")])
    environment.update(OMP_NUM_THREADS=str(args.threads), MKL_NUM_THREADS=str(args.threads))
    args.output.mkdir(mode=0o700)
    command = ["/runtime/python/bin/python3.12", "-s", "/candidate/frozen_rule_head.py",
               "/checkpoint", "/train.tsv", "/evaluate.tsv", "/out/candidate",
               "--weights-sha256", BASELINE_WEIGHTS, "--threads", str(args.threads),
               "--original-choice"]
    sandbox = sandbox_argv(command, mounts, build_output=args.output.resolve(),
                           environment=environment, dev_null=True)
    sandbox[1:1] = ["--dev-bind", "/dev/urandom", "/dev/urandom"]
    subprocess.run(sandbox, env={}, check=True, timeout=240)


if __name__ == "__main__":
    main()
