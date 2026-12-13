"""Run one PushT lane phase inside the shared CPU worker."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys

from grade import digest, single

HERE = Path(__file__).resolve().parent
REGISTRY = Path("/data/violet/public-models")
ATLAS = REGISTRY / "capability-atlas-01" / "latent"
SOURCE_REV = "15a5538d492ae524c64cb18cc56a2d70611e877e"
SIMULATOR = ATLAS / "simulator"
UPSTREAM = REGISTRY / "implementations/lucas-maes/le-wm/8edfeb336732b5f3ce7b8b210d0ba370a09e2cac"
MODEL = REGISTRY / "baselines/lewm-pusht/22b330c28c27ead4bfd1888615af1340e3fe9052"
PINS = {
    ATLAS / "inputs.json": "25b895ca41351f28ba969bb9ce6529f9d7cc85fe1789a22707e1bc4e04eef10e",
    SIMULATOR / "stable-worldmodel.tar.gz": "e360bae534256d33728971b67afb3721d26b12c69b32dd4aca2db6cfdfe7768d",
    UPSTREAM / "jepa.py": "41bad7fd21e0f14aea4c9c3d39a9c87037e787746d953ab62cdc0677e938ce96",
    UPSTREAM / "module.py": "0b258a9e8dc24c29fcb1e8c50a09ec78b8ea85aeb79e21dd8adf712396646620",
    MODEL / "weights.pt": "48938400ae3464c9680731287f583a9cb516f55a8ec64ea13a91be47fb15b607",
    MODEL / "config.json": "2564086e961e7b5c7c04dffc451091115b389a590645ff19653c64fd0bc16e09",
}
PYTHON = Path("/data/violet/composite-v1/proposals/upstream/python/cpython-3.12.16-linux-x86_64-gnu/bin/python3.12")


def checked_pins():
    verified = {}
    for path, expected in PINS.items():
        actual = digest(path)
        if actual != expected:
            raise ValueError(f"released artifact did not match its pin: {path.name}")
        verified[path.relative_to(REGISTRY).as_posix()] = actual
    return verified


def python(name, *args, environment=None):
    return subprocess.run([str(PYTHON), "-B", str(HERE / name), *map(str, args)], check=False,
                          env=environment).returncode


def write(path, data):
    with path.open("x") as output:
        print(json.dumps(data, sort_keys=True, allow_nan=False), file=output)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("phase", choices=("stage", "admit", "infer", "grade"))
    parser.add_argument("roster", choices=("qualification", "development", "held"))
    parser.add_argument("--stage", type=Path)
    parser.add_argument("--admission", type=Path)
    parser.add_argument("--inference", type=Path)
    args = parser.parse_args()
    output = Path(os.environ["VIOLET_X30_ARTIFACTS"])
    if args.phase == "stage":
        write(output / "pins.json", checked_pins())
        environment = dict(os.environ)
        environment["PYTHONPATH"] = os.pathsep.join(map(str, [
            SIMULATOR / "packages", REGISTRY / "module-survey-01/latents/runtime"]))
        return python("stage.py", SIMULATOR / f"stable-worldmodel-{SOURCE_REV}/stable_worldmodel",
                      ATLAS / "inputs.json", output, args.roster, environment=environment)
    if args.phase == "admit":
        return python("grade.py", args.roster, args.stage, output / "admission.json")
    if args.phase == "infer":
        source = args.stage / "candidate.jsonl"
        source_sha = digest(source)
        receipt = single(args.stage / "projections.jsonl")
        admission = json.loads((args.admission / "admission.json").read_text())
        if (not admission["admitted"] or admission["roster"] != args.roster
                or admission["oracle_sha256"] != receipt["sha256"]["oracle.jsonl"]):
            raise ValueError("candidate roster lacks matching frozen physics admission")
        if receipt["roster"] != args.roster or receipt["sha256"][source.name] != source_sha:
            raise ValueError("candidate archive and frozen receipt disagree")
        write(output / "pins.json", checked_pins())
        predictions = output / "predictions.jsonl"
        code = python("run_inference.py", "--stream", source, predictions, output / "diagnostics.jsonl")
        if predictions.is_file():
            write(output / "prediction-seal.json", {"candidate_sha256": source_sha,
                                                    "prediction_sha256": digest(predictions),
                                                    "worker_exit": code})
        return code
    return python("grade.py", args.roster, args.stage, output / "results.json",
                  "--predictions", args.inference)


if __name__ == "__main__":
    sys.exit(main())
