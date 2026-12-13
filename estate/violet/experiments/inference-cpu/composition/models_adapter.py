"""Run one native operator module and freeze its typed replies."""

from argparse import ArgumentParser
from hashlib import sha256
from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path
import subprocess

from models_run import (
    BASELINE_WEIGHTS, HERE, OPEN_DCODER, ROOT, checked_sources, decode_rows, encode,
    file_hash, jsonl, model_mounts, safe_read, score_dcoder, score_qwen, write_new,
)


QWEN = "qwen-coder-instruct"
DCODER = "opendcoder-rust-operator"
ARCHIVE = Path("/data/violet/public-models")
VENV = Path("/data/violet/composite-v1/proposals/upstream/venv")
MAX_CASES = 64


def typed_cases(raw):
    requests = decode_rows(raw)
    if len(requests) > MAX_CASES:
        raise ValueError(f"operator module supports 1–{MAX_CASES} requests per shard")
    records, seen = [], set()
    for request in requests:
        ident = request["id"]
        case = request["case"]
        if (set(request) != {"id", "case"} or type(ident) is not str or not ident or ident in seen
                or set(case) != {"kind", "prefix", "suffix", "choices"} or case["kind"] != "rust_operator_case"
                or type(case["prefix"]) is not str or not case["prefix"] or type(case["suffix"]) is not str
                or case["choices"] not in (["+", "-"], ["==", "!="])
                or any("[MASK]" in case[key] for key in ("prefix", "suffix"))):
            raise ValueError(f"unsupported typed operator request: {ident!r}")
        seen.add(ident)
        records.append({key: case[key] for key in ("prefix", "suffix", "choices")} | {"id": ident})
    return records


def native_dcoder(archive, venv, destination, records, data):
    # Reuse the source-blind proposal sandbox's runtime and checkpoint bindings.
    spec = spec_from_file_location("violet_proposal_runner", OPEN_DCODER / "run.py")
    proposal_runner = module_from_spec(spec)
    spec.loader.exec_module(proposal_runner)
    checkpoint = archive / "baselines/opendcoder/d0d86d5b99960c05258bb1f8265dd91564dbac67"
    mounts, model, env = proposal_runner.model_mounts(venv, checkpoint)
    mounts.append((HERE / "models_dcoder.py", "/candidate/models_dcoder.py"))
    predictions, metrics = score_dcoder(destination / "logits.jsonl", records, data, mounts, env, audit=False)
    return predictions, {"checkpoint_identity": model, **metrics}


def native_qwen(archive, venv, destination, records, data):
    checkpoint = archive / "baselines/qwen-coder-instruct/ea3f2471cf1b1f0db85067f1ef93848e38e88c25"
    mounts, env, model, weights = model_mounts(venv, checkpoint, BASELINE_WEIGHTS)
    result, wall = score_qwen(destination / "qwen", records, data, mounts, env, model, weights)
    return decode_rows(result), {"sandbox_wall_ns": wall, "checkpoint_identity": model}


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("module", choices=(QWEN, DCODER))
    parser.add_argument("cases", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--archive", type=Path, default=ARCHIVE)
    parser.add_argument("--venv", type=Path, default=VENV)
    args = parser.parse_args()
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True, timeout=5).strip()
    sources = checked_sources(revision, extra=(Path(__file__), OPEN_DCODER / "run.py",
                                               ROOT / "experiments/local-benchmarks/campaign_runner.py"))
    raw = safe_read(args.cases, 1024 * 1024)
    records = typed_cases(raw)
    data = b"".join(map(encode, records))
    args.output.mkdir(mode=0o700)
    native = native_qwen if args.module == QWEN else native_dcoder
    predictions, details = native(args.archive, args.venv, args.output, records, data)
    path = args.output / "predictions.jsonl"
    jsonl(path, [{"id": result["id"], "prediction": {"kind": "rust_operator_prediction",
                                                  "operator": result["operator"]}}
                 for result in predictions])
    write_new(args.output / "identity.json", encode({
        "git_commit": revision, "module": args.module, "cases": len(records), "sources_sha256": sources,
        "typed_cases_sha256": sha256(raw).hexdigest(), "adapter_input_sha256": sha256(data).hexdigest(),
        "native": details, "output_sha256": {file.relative_to(args.output).as_posix(): file_hash(file)
                                              for file in args.output.rglob("*") if file.is_file()},
    }))


if __name__ == "__main__":
    main()
