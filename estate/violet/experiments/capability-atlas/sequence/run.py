"""Stage source-only XSum shards and run a pinned text candidate offline."""

from argparse import ArgumentParser
from hashlib import sha256
from importlib.util import module_from_spec, spec_from_file_location
import json
from pathlib import Path
from subprocess import check_output
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
NATIVE = ROOT / "experiments/intelligence-modules/other"
ARCHIVE = Path("/data/violet/public-models/capability-atlas-01/sequence")
PROTOCOL = "cc5f74b9b46ce4cf068dc143c1cb96ff1c4f9b8c"
PARQUET = "224e9dbc6fed987759c1954603b43cb280b8d475d78893779130aa707d967ed7"
BINS = (256, 512, 1024, 1536)
OLD = 16
DEPENDENCIES = (
    NATIVE / "run.py",
    NATIVE / "text_bridge.py",
    ROOT / "experiments/public-models/rust-tune/model_run.py",
    ROOT / "experiments/local-benchmarks/run.py",
    ROOT / "experiments/composite/proposals/python-resolved.txt",
)


def file_hash(path):
    with path.open("rb") as stream:
        from hashlib import file_digest
        return file_digest(stream, "sha256").hexdigest()


def encode(value):
    return (json.dumps(value, ensure_ascii=False, sort_keys=True, allow_nan=False) + "\n").encode()


def write(path, data):
    with path.open("xb") as output:
        output.write(data)


def source_hashes(commit, paths):
    hashes = {}
    for path in paths:
        name = str(path.relative_to(ROOT))
        committed = check_output(["git", "-C", ROOT, "show", f"{commit}:{name}"])
        digest = sha256(committed).hexdigest()
        if file_hash(path) != digest:
            raise ValueError(f"{name} differs from frozen revision {commit}")
        hashes[name] = digest
    return hashes


def project(args):
    from pyarrow import __version__ as pyarrow_version
    from pyarrow.parquet import read_table

    sources = source_hashes(args.revision, [HERE / "run.py"])
    archive = args.archive
    parquet = archive / "xsum-test.parquet"
    if file_hash(parquet) != PARQUET:
        raise ValueError("unexpected public XSum parquet")
    rows = read_table(parquet, columns=["id", "document"]).to_pylist()
    used = {row["id"] for row in rows[:OLD]}
    selected = {cap: [] for cap in BINS}
    for row_index, article in enumerate(rows[OLD:], OLD):
        raw = article["document"].encode("utf-8")
        eligible = [cap for cap in BINS if len(raw) >= cap]
        if not eligible or article["id"] in used:
            continue
        cap = max(eligible)
        if len(selected[cap]) == 2:
            continue
        used.add(article["id"])
        text = raw[:cap].decode("utf-8", errors="ignore")
        prefix = text.encode("utf-8")
        record = {"id": article["id"], "case": {"kind": "article", "text": text, "cap": cap}}
        cuts = [prefix.rindex(b" ", 0, cap // denominator) for denominator in (4, 2)]
        if not 0 < cuts[0] < cuts[1] < len(prefix):
            raise ValueError("unusable preregistered fragment cuts")
        manifest = {"id": record["id"], "cap": cap, "test_row_zero_based": row_index,
                    "article_bytes": len(raw), "prefix_bytes": len(prefix), "cuts": cuts,
                    "prefix_sha256": sha256(prefix).hexdigest(),
                    "suffix_sha256": sha256(prefix[cuts[1]:]).hexdigest()}
        selected[cap].append((record, manifest))
        if all(len(values) == 2 for values in selected.values()):
            break
    manifest = {"parquet_sha256": PARQUET, "protocol_commit": PROTOCOL,
                "projection_commit": args.revision, "projection_source_sha256": sources,
                "pyarrow_version": pyarrow_version,
                "excluded_test_ids": [row["id"] for row in rows[:OLD]], "shards": []}
    for index in range(2):
        records, metadata = zip(*(selected[cap][index] for cap in BINS), strict=True)
        data = b"".join(map(encode, records))
        name = f"shard-{index + 1}.jsonl"
        write(archive / name, data)
        manifest["shards"].append({"name": name, "sha256": sha256(data).hexdigest(), "cases": metadata})
    write(archive / "inputs.json", (json.dumps(manifest, indent=2, sort_keys=True) + "\n").encode())


def native_runner():
    sys.path.insert(0, str(NATIVE))
    spec = spec_from_file_location("native_text_runner", NATIVE / "run.py")
    module = module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def score(args):
    native = native_runner()
    archive = args.archive
    sources = source_hashes(args.revision, [HERE / "bridge.py", HERE / "run.py", *DEPENDENCIES])
    protocol = source_hashes(PROTOCOL, [HERE / "protocol.md"])
    manifest_path = HERE / "inputs.json"
    sources.update(source_hashes(args.revision, [manifest_path]))
    manifest = json.loads(manifest_path.read_text())
    shard = manifest["shards"][args.shard - 1]
    data = native.safe_read(archive / shard["name"], 64 * 1024)
    if sha256(data).hexdigest() != shard["sha256"]:
        raise ValueError("source-only shard differs from fixture manifest")
    records = [json.loads(line) for line in data.split(b"\n") if line]
    if [row["id"] for row in records] != [row["id"] for row in shard["cases"]]:
        raise ValueError("source-only shard order differs from fixture manifest")
    command, (mounts, environment, identity) = native.text_command(
        args.model, args.checkpoint, args.venv, batch_size=1,
    )
    command = [*command[:2], "/candidate/sequence_bridge.py", args.model, "/checkpoint", str(args.shard)]
    mounts = [mount for mount in mounts if mount[1] != "/candidate/text_bridge.py"]
    mounts.append((HERE / "bridge.py", "/candidate/sequence_bridge.py"))
    output, elapsed = native.run_sandbox(command, mounts, data, environment)
    rows = [json.loads(line) for line in output.split(b"\n") if line]
    if len(rows) != 5 or [row["id"] for row in rows[1:]] != [row["id"] for row in records]:
        raise ValueError("candidate scores violate shard coverage or ordering")
    weight_path = args.checkpoint / "model.safetensors"
    if file_hash(weight_path) != identity["checkpoint_sha256"]["model.safetensors"]:
        raise ValueError("checkpoint hash changed after run")
    identity.update({"model": args.model, "git_commit": args.revision, "protocol_commit": PROTOCOL,
                     "protocol_source_sha256": protocol, "candidate_sources_sha256": sources,
                     "checkpoint_weights_bytes": weight_path.stat().st_size,
                     "input_sha256": shard["sha256"], "predictions_sha256": sha256(output).hexdigest(),
                     "sandbox_wall_ns": elapsed, "shard": args.shard})
    destination = archive / args.output
    destination.mkdir(mode=0o700)
    write(destination / "predictions.jsonl", output)
    write(destination / "identity.json", encode(identity))


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--archive", type=Path, default=ARCHIVE)
    subparsers = parser.add_subparsers(dest="mode", required=True)
    project_parser = subparsers.add_parser("project")
    project_parser.add_argument("revision")
    score_parser = subparsers.add_parser("score")
    score_parser.add_argument("revision")
    score_parser.add_argument("model", choices=("gpt2", "mamba-130m"))
    score_parser.add_argument("shard", type=int, choices=(1, 2))
    score_parser.add_argument("output")
    score_parser.add_argument("--checkpoint", type=Path, required=True)
    score_parser.add_argument("--venv", type=Path, required=True)
    args = parser.parse_args()
    (project if args.mode == "project" else score)(args)


if __name__ == "__main__":
    main()
