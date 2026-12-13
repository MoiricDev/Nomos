"""Run fixed Rust endpoint observations through the offline candidate sandbox."""

from argparse import ArgumentParser
from dataclasses import dataclass
from hashlib import sha256
from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path
import json
import subprocess
import sys

HERE = Path(__file__).resolve().parent
EXPERIMENTS = HERE.parents[2]
sys.path.insert(0, str(EXPERIMENTS / "public-models/rust-tune"))
from model_run import BASELINE_WEIGHTS, REVISION, encode, file_hash, model_mounts, run_sandbox, write_new


PINS = {
    "qwen-coder-instruct": {
        "revision": REVISION, "case_id": "Rust/146",
        "source_projection": "rust-tune-01/fixtures/heldout.jsonl",
        "projection_sha256": "646fa0c2dd3c18cda02c41f6c9c941876e0a7ada76196204e1e934ebe7df22f8",
        "case_sha256": "2bb3c1f80d500ca48ba85635cbe0bec1cc10b26b2314065f4a94575d647f9b66",
        "scope": "Single previously evaluated Rust input, two-token operator completion via Qwen.forward",
    },
    "opendcoder": {
        "revision": "d0d86d5b99960c05258bb1f8265dd91564dbac67", "case_id": "a0ac7dc5ee9c5a3495862e37",
        "source_projection": "composite-v1/public/dev-01.jsonl",
        "projection_sha256": "2378b805d6d2dfc2ff5d550f73ec338126fc9af712478ae29b284f8e79fb98f5",
        "case_sha256": "702429324525814f07c4bbcccfdad9d162a9de1b1e93a4201efc5246655ddf4e",
        "scope": "Single reused development repair input, one masked bidirectional Denoiser.score with two logits per slot",
    },
}


@dataclass
class Prepared:
    module: str
    projection: Path
    data: bytes
    checkpoint: Path
    command: list[str]
    mounts: list[tuple[Path, str]]
    environment: dict[str, str]
    identity: dict
    weights_sha: str


def build_mounts(module, venv, checkpoint):
    if module == "qwen-coder-instruct":
        mounts, environment, identity, _weights = model_mounts(venv, checkpoint, BASELINE_WEIGHTS)
        return mounts, environment, identity, BASELINE_WEIGHTS

    spec = spec_from_file_location("violet_composite_proposal_runner", EXPERIMENTS / "composite/proposals/run.py")
    proposals = module_from_spec(spec)
    spec.loader.exec_module(proposals)
    mounts, identity, environment = proposals.model_mounts(venv, checkpoint)
    if identity["upstream_revision"] != PINS[module]["revision"]:
        raise ValueError("Open-dCoder runner no longer uses the frozen revision")
    return mounts, environment, identity, identity["checkpoint"]["model.safetensors"]


def prepare(module, venv, registry, archive):
    pin = PINS[module]
    if module == "opendcoder":
        projection = registry.parent / pin["source_projection"]
    else:
        projection = registry / pin["source_projection"]
    source = projection.read_bytes()
    data = (archive / f"{module}.input.jsonl").read_bytes()
    if (sha256(source).hexdigest() != pin["projection_sha256"]
            or source.splitlines(keepends=True)[0] != data
            or sha256(data).hexdigest() != pin["case_sha256"]
            or json.loads(data)["id"] != pin["case_id"]):
        raise ValueError("input differs from the first record of its frozen projection")
    checkpoint = registry / "baselines" / module / pin["revision"]
    mounts, environment, identity, weights_sha = build_mounts(module, venv, checkpoint)
    mounts.append((HERE / "trace.py", "/candidate/trace.py"))
    command = ["/runtime/python/bin/python3.12", "-s", "/candidate/trace.py", module, "/checkpoint"]
    return Prepared(module, projection, data, checkpoint, command, mounts, environment, identity, weights_sha)


def record(prepared, output, elapsed, archive, source_revision):
    module = prepared.module
    pin = PINS[module]
    result = json.loads(output)
    if (result["case_id"] != pin["case_id"] or result["case_sha256"] != pin["case_sha256"]
            or not result["parity"]["readout_equal"]
            or file_hash(prepared.checkpoint / "model.safetensors") != prepared.weights_sha):
        raise ValueError("candidate result or checkpoint failed its replay identity check")
    storage_names = {
        parameter["checkpoint_tensor"]
        for value in result["observations"].values() for parameter in value["parameters"]
    }
    if result["external_readout"]:
        storage_names.add(result["external_readout"]["checkpoint_tensor"])
    with (prepared.checkpoint / "model.safetensors").open("rb") as stream:
        header = json.loads(stream.read(int.from_bytes(stream.read(8), "little")))
    checkpoint_tensors = {name: header[name] for name in sorted(storage_names)}
    result.update(bundle_id=module, checkpoint_id=pin["revision"], weights_sha256=prepared.weights_sha,
                  status="observed", execution_scope=pin["scope"], source_revision=source_revision,
                  source_projection=str(prepared.projection), source_projection_sha256=pin["projection_sha256"],
                  result_sha256=sha256(encode(result["result"])).hexdigest(), runtime_identity=prepared.identity,
                  sandbox_wall_ns=elapsed, checkpoint_tensors=checkpoint_tensors,
                  trace_source_sha256=file_hash(HERE / "trace.py"),
                  runner_source_sha256=file_hash(Path(__file__)), raw_sandbox_sha256=sha256(output).hexdigest())
    write_new(archive / f"{module}.raw.json", output)
    write_new(archive / f"{module}.json", encode(result))
    return result


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--venv", type=Path, required=True)
    parser.add_argument("--registry", type=Path, required=True)
    parser.add_argument("--archive", type=Path, required=True)
    parser.add_argument("--pair-output", type=Path)
    parser.add_argument("--source-revision", required=True)
    parser.add_argument("modules", nargs="+", choices=PINS.keys())
    args = parser.parse_args()
    revision = subprocess.check_output(["git", "-C", str(HERE), "rev-parse", "HEAD"], text=True).strip()
    if revision != args.source_revision:
        raise ValueError("working source must descend from the frozen revision")
    for path in (HERE, EXPERIMENTS / "public-models/rust-tune", EXPERIMENTS / "local-benchmarks",
                 EXPERIMENTS / "composite/proposals"):
        subprocess.run(["git", "-C", str(HERE), "diff", "--exit-code", "HEAD", "--", str(path)], check=True)
    venv = args.venv.resolve(strict=True)
    registry = args.registry.resolve(strict=True)
    archive = args.archive.resolve(strict=True)
    if args.pair_output is not None:
        from pair import execute

        if set(args.modules) != set(PINS) or len(args.modules) != len(PINS):
            raise ValueError("paired execution requires one of each pinned module")
        prepared = [prepare(module, venv, registry, archive) for module in args.modules]
        execute(prepared, archive, args.pair_output, revision, record)
    else:
        for module in args.modules:
            prepared = prepare(module, venv, registry, archive)
            output, elapsed = run_sandbox(prepared.command, prepared.mounts, prepared.data,
                                          prepared.environment)
            record(prepared, output, elapsed, archive, revision)


if __name__ == "__main__":
    main()
