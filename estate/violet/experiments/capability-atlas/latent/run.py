"""Run an atlas adapter in the pinned survey namespace with a single input stream."""
import argparse
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
SURVEY = HERE.parents[1] / "intelligence-modules/latents"
sys.path.insert(0, str(SURVEY))
from run_offline import CODI, COCONUT, LEWM, REGISTRY, mount_extra, sandbox, weights


def dispatch(task):
    if task.startswith("pusht"):
        model = weights("lewm-pusht")
        upstream = REGISTRY / "implementations" / LEWM
        mounts = [(HERE / "world.py", "/adapter/world.py"),
                  (SURVEY / "infer_pusht.py", "/adapter/infer_pusht.py"),
                  (model / "weights.pt", "/weights"), (model / "config.json", "/config.json"),
                  (upstream / "module.py", "/adapter/lewm_module.py"),
                  (upstream / "jepa.py", "/adapter/lewm_jepa.py"),
                  (REGISTRY / "runtime/cram-extras/einops", "/extra/einops")]
        mounts += mount_extra("PIL") + mount_extra("pillow")
        mode = "encode" if task.endswith("encode") else "predict"
        if task.startswith("pusht-sim"):
            mounts += [(HERE / "world_simulator.py", "/adapter/world_simulator.py")]
            return sandbox(["/adapter/world_simulator.py", mode], mounts)
        return sandbox(["/adapter/world.py", mode], mounts)
    mounts = [(HERE / "text.py", "/adapter/text.py"), (SURVEY / "infer_text.py", "/adapter/infer_text.py"),
              (weights("gpt2"), "/gpt2")]
    if task == "prontoqa_boolean":
        mounts += [(weights("coconut-prontoqa") / "checkpoint_37", "/weights"),
                   (REGISTRY / "implementations" / COCONUT, "/adapter/coconut.py")]
    else:
        mounts += [(weights("codi-gpt2") / "pytorch_model.bin", "/weights"),
                   (REGISTRY / "implementations" / CODI, "/adapter/model.py")]
        for package in ("accelerate", "peft", "psutil"):
            mounts += mount_extra(package)
    if task == "gsm8k-batch":
        mounts += [(HERE / "codi_batch.py", "/adapter/codi_batch.py")]
        return sandbox(["/adapter/codi_batch.py"], mounts)
    return sandbox(["/adapter/text.py", task], mounts)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("task", choices=("prontoqa_boolean", "gsm8k_numeric", "gsm8k-batch", "pusht", "pusht-encode", "pusht-sim", "pusht-sim-encode"))
    parser.add_argument("--stream", nargs=3, type=Path, metavar=("INPUT", "OUTPUT", "DIAGNOSTICS"))
    args = parser.parse_args()
    if args.stream is None:
        return dispatch(args.task)
    cases_path, output_path, log_path = args.stream
    with cases_path.open() as cases, output_path.open("x") as output, log_path.open("x") as logs:
        return subprocess.run([sys.executable, "-B", __file__, args.task], stdin=cases,
                              stdout=output, stderr=logs, check=False).returncode


if __name__ == "__main__":
    sys.exit(main())
