"""Expose to the released LeWM only the published model and a case input stream."""
import argparse
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
SURVEY = HERE.parents[1] / "intelligence-modules" / "latents"
ATLAS = HERE.parents[1] / "capability-atlas" / "latent"
sys.path.insert(0, str(SURVEY))
from run_offline import LEWM, REGISTRY, mount_extra, sandbox, weights


def run_model(diagnostic=None):
    if diagnostic == "geometry":
        norm = REGISTRY / "capability-atlas-01/latent/inputs.json"
        mounts = [(HERE / "readout_geometry.py", "/adapter/readout_geometry.py"),
                  (norm, "/normalization.json")]
        return sandbox(["/adapter/readout_geometry.py"], mounts + mount_extra("PIL") + mount_extra("pillow"))
    model = weights("lewm-pusht")
    upstream = REGISTRY / "implementations" / LEWM
    mounts = [(HERE / "predict.py", "/adapter/predict.py"),
              (ATLAS / "world.py", "/adapter/world.py"),
              (SURVEY / "infer_pusht.py", "/adapter/infer_pusht.py"),
              (model / "weights.pt", "/weights"), (model / "config.json", "/config.json"),
              (upstream / "module.py", "/adapter/lewm_module.py"),
              (upstream / "jepa.py", "/adapter/lewm_jepa.py"),
              (REGISTRY / "runtime/cram-extras/einops", "/extra/einops")]
    mounts += mount_extra("PIL") + mount_extra("pillow")
    if diagnostic is None:
        return sandbox(["/adapter/predict.py"], mounts)
    mounts.append((HERE / "action_diagnostic.py", "/adapter/action_diagnostic.py"))
    return sandbox(["/adapter/action_diagnostic.py", diagnostic], mounts)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--stream", nargs=3, type=Path, metavar=("INPUT", "OUTPUT", "DIAGNOSTICS"))
    parser.add_argument("--action-diagnostic", choices=("forecast", "endpoints", "geometry"))
    args = parser.parse_args()
    if args.stream is None:
        return run_model(args.action_diagnostic)
    case, prediction, diagnostics = args.stream
    with case.open() as source, prediction.open("x") as output, diagnostics.open("x") as logs:
        command = [sys.executable, "-B", __file__]
        if args.action_diagnostic is not None:
            command += ["--action-diagnostic", args.action_diagnostic]
        return subprocess.run(command, stdin=source,
                              stdout=output, stderr=logs, check=False).returncode


if __name__ == "__main__":
    sys.exit(main())
