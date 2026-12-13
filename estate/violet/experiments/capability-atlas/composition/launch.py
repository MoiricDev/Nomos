"""Stage official inputs and freeze one offline native run."""
import argparse
import csv
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryFile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1] / "intelligence-modules/puzzles"))
import run as native_runner

REGISTRY = native_runner.REGISTRY
ARCHIVE = REGISTRY / "capability-atlas-01/composition"
DATA = native_runner.SCRATCH / "data/maze-hard.csv"
DATA_SHA256 = "5120d52088fb3f8036e62e90103808a79ba58847d8601f9451f40991b0903a62"
TOKEN = str.maketrans("# SGo", "12345")


def read_tsv(path):
    return [line.split("\t") for line in path.read_text().splitlines()]


def write_tsv(path, rows):
    native_runner.write_frozen(path, "".join("\t".join(row) + "\n" for row in rows).encode())


def stage(column, filename):
    if native_runner.sha(DATA) != DATA_SHA256:
        raise ValueError("Maze-Hard test.csv hash mismatch")
    with DATA.open(newline="") as stream:
        official = list(csv.DictReader(stream))
    rows = [(f"maze_hard-{index:06}", official[index][column].translate(TOKEN))
            for index in range(128, 140)]
    for case_id, board in rows:
        if len(board) != 900 or set(board) - set("1234" if column == "question" else "12345"):
            raise ValueError(f"malformed dataset row: {case_id}")
        if board.count("3") != 1 or board.count("4") != 1:
            raise ValueError(f"missing or duplicate endpoints: {case_id}")
    write_tsv(ARCHIVE / filename, rows)


def infer(engine, input_path, output_prefix, revision):
    repo, implementation_revision = native_runner.SOURCE[engine]
    source = REGISTRY / "implementations" / repo / implementation_revision
    argv, artifact_hashes = native_runner.sandbox(engine, "maze_hard", 4, source)
    # Reuse the public puzzle runner's namespaces, selected model modules,
    # runtime, dependency paths and limits. Replace only its adapter entry point.
    adapter = HERE / "compose_native.py"
    mountpoint = "/adapter/compose_native.py"
    remount = argv.index("--remount-ro")
    argv[remount:remount] = ["--ro-bind", str(adapter), mountpoint]
    entrypoint = argv.index("/adapter/native.py", argv.index("--"))
    argv[entrypoint:] = [mountpoint, engine]
    artifact_hashes[mountpoint] = native_runner.sha(adapter)
    expected = [row[0] for row in read_tsv(input_path)]
    with input_path.open("rb") as stdin, TemporaryFile() as stdout, TemporaryFile() as stderr:
        try:
            status = subprocess.run(argv, stdin=stdin, stdout=stdout, stderr=stderr,
                                    preexec_fn=native_runner.limit_output, timeout=240, env={}).returncode
        except subprocess.TimeoutExpired:
            status = 124
        stdout.seek(0)
        stderr.seek(0)
        predictions = stdout.read(native_runner.LIMIT)
        diagnostics = stderr.read(native_runner.LIMIT)
    native_runner.write_frozen(output_prefix.with_suffix(".stderr"), diagnostics)
    record = {
        "engine": engine, "task": "maze_hard", "source_revision": revision,
        "implementation_revision": implementation_revision,
        "checkpoint_revision": native_runner.BUNDLE[engine].split("/")[-1],
        "inputs_sha256": native_runner.sha(input_path), "artifact_sha256": artifact_hashes,
        "launcher_sha256": native_runner.sha(Path(__file__)),
        "protocol_sha256": native_runner.sha(HERE / "protocol.md"),
        "stderr_sha256": native_runner.sha(output_prefix.with_suffix(".stderr")),
        "case_count": len(expected), "candidate_exit": status,
    }
    if status == 0:
        rows = [line.split("\t") for line in predictions.decode().splitlines()]
        if [row[0] for row in rows] != expected or any(len(row) != 5 for row in rows):
            raise ValueError("prediction framing or ID coverage mismatch")
        if engine == "hrm" and any(len(grid) != 900 or set(grid) - set("012345")
                                   for row in rows for grid in row[1:]):
            raise ValueError("unexpected native grid shape or token")
        out = output_prefix.with_suffix(".tsv")
        native_runner.write_frozen(out, predictions)
        record["predictions_sha256"] = native_runner.sha(out)
    native_runner.write_frozen(output_prefix.with_suffix(".run.json"),
                               (json.dumps(record, indent=2) + "\n").encode())
    if status:
        print(diagnostics.decode(errors="replace"), file=sys.stderr)
    return status


def join():
    cases = read_tsv(ARCHIVE / "cases.tsv")
    proposals = read_tsv(ARCHIVE / "hrm.tsv")
    if [row[0] for row in cases] != [row[0] for row in proposals]:
        raise ValueError("case and proposal IDs differ")
    write_tsv(ARCHIVE / "rank-input.tsv",
              [case + proposal[1:] for case, proposal in zip(cases, proposals, strict=True)])


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("mode", choices=("cases", "answers", "join", "hrm", "ebr"))
    cli.add_argument("--revision")
    args = cli.parse_args()
    if args.mode == "cases":
        stage("question", "cases.tsv")
    elif args.mode == "answers":
        stage("answer", "answers.tsv")
    elif args.mode == "join":
        join()
    else:
        if not args.revision:
            cli.error("--revision is required for model runs")
        filename = "cases.tsv" if args.mode == "hrm" else "rank-input.tsv"
        return infer(args.mode, ARCHIVE / filename, ARCHIVE / args.mode, args.revision)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
