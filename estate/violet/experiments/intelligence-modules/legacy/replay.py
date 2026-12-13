"""Re-express byte-bound prior graph and Rust predictions, then verify preservation."""

from argparse import ArgumentParser
from hashlib import sha256
from pathlib import Path
import json
import subprocess


HERE = Path(__file__).resolve().parent
EXPERIMENTS = HERE.parents[1]
ARCHIVE = Path("/data/violet")
SURVEY = ARCHIVE / "public-models/module-survey-01"
COMPOSITE = ARCHIVE / "composite-v1"
QWEN = ARCHIVE / "public-models/rust-tune-01"
GRAPH = EXPERIMENTS / "local-benchmarks/tasks/graph-reachability"
OPS = (
    ("graph-reachability-reference", "graph", None, GRAPH / "input.txt", GRAPH / "expected.txt",
     "cb8c46dbd35ebc9c5d4509c535fecfb73980ba602206db1e5c2e1be383523dea",
     "292206f11a851c16068b20d9eb23636f1e5523848515fc26c27c84f6c0fc67a9",
     ARCHIVE / "local-benchmarks/public-replay-20261118/worker.json"),
    ("qwen-coder-instruct", "rust-operator", None, QWEN / "fixtures/heldout.jsonl",
     QWEN / "heldout-baseline/predictions.jsonl",
     "646fa0c2dd3c18cda02c41f6c9c941876e0a7ada76196204e1e934ebe7df22f8",
     "ba1b58be2c689047d090e83018401b6a6ffdb418b92251f2a7def9b729102849",
     QWEN / "heldout-baseline.worker.json"),
)
POOL_INPUT_SHA = "2378b805d6d2dfc2ff5d550f73ec338126fc9af712478ae29b284f8e79fb98f5"
POOL_ARGS = (
    ("rust-grammar-proposals", "grammar-8", "native-dev-01",
     "795d146e428865105eedc6a684e684fdc5b225d9c107e21b08b53d015691b27b"),
    ("rust-retrieval-proposals", "retrieval-8", "native-dev-01",
     "795d146e428865105eedc6a684e684fdc5b225d9c107e21b08b53d015691b27b"),
    ("opendcoder", "opendcoder-8", "dcoder-dev-01",
     "df44c0a329608a8854cbc8ee9a1a75b7dfb2a0903d330f322adc6146a06a823c"),
)


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def rows(path):
    return [json.loads(line) for line in path.read_bytes().splitlines()]


def without_kind(record, key):
    return {name: value for name, value in record[key].items() if name != "kind"}


def verify_projection(mode, arm, source, raw_output, requests, predictions):
    if mode == "graph":
        case, = requests
        result, = predictions
        graph, prediction = case["case"], result["prediction"]
        edges, sets, endpoints = (graph[name] for name in ("edges", "set_queries", "endpoint_queries"))
        lines = [[graph["vertices"], len(edges), len(sets), len(endpoints)],
                 *edges, *([start] for start in sets), *endpoints]
        projected_input = "".join(" ".join(map(str, line)) + "\n" for line in lines).encode()
        projected_output = ("".join(",".join(map(str, group)) + "\n" for group in prediction["reachable_sets"])
                            + "".join(str(value).lower() + "\n" for value in prediction["reachable_endpoints"])).encode()
        if case["id"] != result["id"] or projected_input != source.read_bytes() or projected_output != raw_output.read_bytes():
            raise ValueError("graph fixture bytes changed through typed projection")
        return

    actual_sources = rows(source)
    actual_outputs = rows(raw_output)
    if mode == "rust-operator":
        candidate = [{"id": r["id"], **without_kind(r, "case")} for r in requests]
        expected = {r["id"]: r["operator"] for r in actual_outputs}
        projected = {r["id"]: r["prediction"]["operator"] for r in predictions}
    else:
        candidate = [{"id": r["id"], "case": without_kind(r, "case")} for r in requests]
        expected = {r["id"]: r["pool"] for r in actual_outputs if r["arm"] == arm}
        projected = {r["id"]: r["prediction"]["pool"] for r in predictions}
    if candidate != actual_sources or len(predictions) != len(candidate) or projected != expected:
        raise ValueError("Rust fixtures or predictions changed through typed projection")


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("new_directory", type=Path)
    args = parser.parse_args()
    if not args.new_directory.resolve().is_relative_to(SURVEY):
        raise ValueError("write typed replay under the survey archive")
    operations = [*OPS, *(
        (module, "rust-pool", arm, COMPOSITE / "public/dev-01.jsonl",
         COMPOSITE / "proposals" / run / "candidate.jsonl", POOL_INPUT_SHA, digest_expected,
         COMPOSITE / "proposals" / f"{run}-worker.json") for module, arm, run, digest_expected in POOL_ARGS
    )]
    args.new_directory.mkdir(mode=0o700)
    projected = []
    for module, mode, arm, source, raw_output, source_sha, output_sha, receipt in operations:
        if digest(source) != source_sha or digest(raw_output) != output_sha:
            raise ValueError(f"frozen native input or output digest differs for {module}")
        worker = json.loads(receipt.read_bytes())
        if worker["status"] != "passed":
            raise ValueError(f"native worker did not pass for {module}")
        directory = args.new_directory / module
        argv = [args.binary, mode, source, raw_output, *([arm] if arm else []), directory]
        subprocess.run(argv, check=True)
        requests, predictions = (directory / f"{name}.jsonl" for name in ("requests", "predictions"))
        cases, replies = rows(requests), rows(predictions)
        verify_projection(mode, arm, source, raw_output, cases, replies)
        projected.append({
            "module": module, "arm": arm, "records": len(cases),
            "cases": str(requests.resolve().relative_to(SURVEY)), "cases_sha256": digest(requests),
            "predictions": str(predictions.resolve().relative_to(SURVEY)), "predictions_sha256": digest(predictions),
            "native_source_revision": worker["source_revision"], "native_worker": str(receipt),
            "native_worker_sha256": digest(receipt), "native_input": str(source), "native_input_sha256": source_sha,
            "native_output": str(raw_output), "native_output_sha256": output_sha,
        })
    source_revision = subprocess.check_output(["git", "-C", HERE, "rev-parse", "HEAD"], text=True).strip()
    with (args.new_directory / "manifest.json").open("x") as stream:
        json.dump({"semantic_scope": "Prior verified output transport replay", "source_revision": source_revision,
                   "bridge_binary_sha256": digest(args.binary), "modules": projected}, stream, indent=2)
        stream.write("\n")


if __name__ == "__main__":
    main()
