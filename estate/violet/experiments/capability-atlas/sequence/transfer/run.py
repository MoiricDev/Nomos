"""Project published WikiText-2 article prefixes and score both releases offline."""

from argparse import ArgumentParser
from importlib.util import module_from_spec, spec_from_file_location
import json
from pathlib import Path
import re

HERE = Path(__file__).resolve().parent
shared = spec_from_file_location("sequence_runner", HERE.parent / "run.py")
sequence = module_from_spec(shared)
shared.loader.exec_module(sequence)

PROTOCOL = "c5dc93088a36f72af9eb823712106493ae612d22"
ARCHIVE = sequence.ARCHIVE / "transfer"
PARQUET = "5f1bea067869d04849c0f975a2b29c4ff47d867f484f5010ea5e861eab246d91"
HEADING = re.compile(r"= ([^=].*?) =")
CAP = 256


def articles(rows):
    heading = None
    body = []
    for index, row in enumerate(rows):
        line = row["text"]
        match = HEADING.fullmatch(line.strip())
        if match:
            if heading:
                yield (*heading, "".join(body))
            heading = index, match[1]
            body = []
        elif heading and (body or line.strip()):
            body.append(line)
    if heading:
        yield (*heading, "".join(body))


def project(args):
    from pyarrow import __version__ as pyarrow_version
    from pyarrow.parquet import read_table

    sources = sequence.source_hashes(args.revision, [HERE / "run.py"])
    protocol = sequence.source_hashes(PROTOCOL, [HERE / "protocol.md"])
    parquet = args.archive / "wikitext-2-raw-test.parquet"
    if sequence.file_hash(parquet) != PARQUET:
        raise ValueError("WikiText-2 parquet differs from its pinned digest")
    rows = read_table(parquet, columns=["text"]).to_pylist()
    cases, records, seen = [], [], set()
    for index, title, body in articles(rows):
        raw = body.encode("utf-8")
        if title in seen or len(raw) < CAP:
            continue
        seen.add(title)
        prefix = raw[:CAP].decode("utf-8", errors="ignore")
        prefix_bytes = prefix.encode("utf-8")
        id_ = f"wikitext2-{index}"
        records.append({"id": id_, "case": {"kind": "article", "cap": CAP, "text": prefix}})
        cases.append({"id": id_, "heading_row_zero_based": index,
                      "title_sha256": sequence.sha256(title.encode("utf-8")).hexdigest(),
                      "prefix_sha256": sequence.sha256(prefix_bytes).hexdigest(),
                      "article_bytes": len(raw), "prefix_bytes": len(prefix_bytes)})
        if len(cases) == 16:
            break
    if len(cases) != 16:
        raise ValueError("WikiText-2 yielded fewer than 16 eligible articles")
    data = b"".join(map(sequence.encode, records))
    manifest = {"protocol_commit": PROTOCOL, "protocol_sha256": protocol, "source_commit": args.revision,
                "projection_source_sha256": sources, "parquet_sha256": PARQUET,
                "cases": cases, "input_sha256": sequence.sha256(data).hexdigest(),
                "pyarrow_version": pyarrow_version}
    sequence.write(args.archive / "inputs.jsonl", data)
    sequence.write(args.archive / "inputs.json", (json.dumps(manifest, indent=2, sort_keys=True) + "\n").encode())


def score(args):
    native = sequence.native_runner()
    shared_bridge = HERE.parent / "bridge.py"
    manifest_path = HERE / "inputs.json"
    sources = sequence.source_hashes(args.revision, [HERE / "run.py", HERE / "bridge.py", shared_bridge,
        HERE.parent / "run.py", manifest_path, *sequence.DEPENDENCIES])
    protocol = sequence.source_hashes(PROTOCOL, [HERE / "protocol.md"])
    manifest = json.loads(manifest_path.read_text())
    data = native.safe_read(args.archive / "inputs.jsonl", 64 * 1024)
    if sequence.sha256(data).hexdigest() != manifest["input_sha256"]:
        raise ValueError("projected WikiText-2 input mismatch")
    command, (mounts, environment, identity) = native.text_command(
        args.model, args.checkpoint, args.venv, batch_size=1,
    )
    command = [*command[:2], "/candidate/transfer_bridge.py", args.model, "/checkpoint", "1"]
    mounts = [mount for mount in mounts if mount[1] != "/candidate/text_bridge.py"]
    mounts.extend([(HERE / "bridge.py", "/candidate/transfer_bridge.py"),
                   (shared_bridge, "/candidate/sequence_bridge.py")])
    output, elapsed = native.run_sandbox(command, mounts, data, environment)
    rows = [json.loads(line) for line in output.split(b"\n") if line]
    if len(rows) != 17 or [row["id"] for row in rows[1:]] != [row["id"] for row in manifest["cases"]]:
        raise ValueError("incomplete or misordered WikiText-2 predictions")
    weights = args.checkpoint / "model.safetensors"
    if sequence.file_hash(weights) != identity["checkpoint_sha256"]["model.safetensors"]:
        raise ValueError("model weights changed during transfer execution")
    identity.update({"model": args.model, "git_commit": args.revision, "protocol_commit": PROTOCOL,
                     "protocol_source_sha256": protocol, "source_files_sha256": sources,
                     "input_sha256": manifest["input_sha256"], "predictions_sha256": sequence.sha256(output).hexdigest(),
                     "sandbox_wall_ns": elapsed})
    destination = args.archive / args.model
    destination.mkdir(mode=0o700)
    sequence.write(destination / "predictions.jsonl", output)
    sequence.write(destination / "identity.json", sequence.encode(identity))


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--archive", type=Path, default=ARCHIVE)
    modes = parser.add_subparsers(dest="mode", required=True)
    project_parser = modes.add_parser("project")
    project_parser.add_argument("revision")
    score_parser = modes.add_parser("score")
    score_parser.add_argument("revision")
    score_parser.add_argument("model", choices=("gpt2", "mamba-130m"))
    score_parser.add_argument("--checkpoint", type=Path, required=True)
    score_parser.add_argument("--venv", type=Path, required=True)
    args = parser.parse_args()
    (project if args.mode == "project" else score)(args)


if __name__ == "__main__":
    main()
