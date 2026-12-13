"""Run one frozen structured experiment in the X-26 offline sandbox."""
import argparse
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryFile

HERE = Path(__file__).resolve().parent
PUZZLES = HERE.parents[1] / "intelligence-modules/puzzles"
sys.path.insert(0, str(PUZZLES))

import run


def launch(key, fixture, outfile):
    engine, task = key.split("/")
    design_file = HERE / "design.json"
    design = json.loads(design_file.read_text())[key]
    manifest = json.loads((fixture / "fixture.json").read_text())
    filename = f"{task}.cram.pairs.jsonl" if engine == "cram" else f"{task}.cases.jsonl"
    cases = fixture / filename
    case_sha = run.sha(cases)
    ids = [json.loads(line)["id"] for line in cases.read_text().splitlines()]
    expected = manifest["pencil"] if task == "pencil" else manifest["native"][task]
    expected_ids = (expected["previous_ids"] + expected["fresh_ids"]
                    if engine == "cram" else expected["fresh_ids"][:4])
    if ids != expected_ids or len(ids) != design["n"] or case_sha != manifest["files"][filename]:
        raise ValueError("frozen case roster, denominator or hash mismatch")
    repo, implementation = run.SOURCE[engine]
    source = run.REGISTRY / "implementations" / repo / implementation
    argv, hashes = run.sandbox(engine, task, max(design["depths"], default=1), source)
    candidate = HERE / "candidate.py"
    place = argv.index("--remount-ro")
    for origin, target in ((candidate, "/adapter/candidate.py"), (design_file, "/adapter/design.json")):
        argv[place:place] = ["--ro-bind", str(origin), target]
        hashes[target] = run.sha(origin)
    argv[argv.index("/adapter/native.py", argv.index("--")):] = ["/adapter/candidate.py", engine, task]

    revision = subprocess.check_output(["git", "-C", str(HERE), "rev-parse", "HEAD"], text=True).strip()
    with cases.open("rb") as stdin, TemporaryFile() as stdout, TemporaryFile() as stderr:
        try:
            status = subprocess.run(argv, stdin=stdin, stdout=stdout, stderr=stderr,
                                    preexec_fn=run.limit_output, timeout=240, env={}).returncode
        except subprocess.TimeoutExpired:
            status = 124
        stdout.seek(0)
        stderr.seek(0)
        candidate_output, diagnostic = stdout.read(run.LIMIT), stderr.read(run.LIMIT)
    run.write_frozen(outfile.with_suffix(".stderr"), diagnostic)
    result = {"key": key, "ids": ids, "candidate_exit": status,
              "checkpoint_revision": run.BUNDLE[engine].split("/")[-1],
              "checkpoint_filename": run.WEIGHTS[engine, task],
              "implementation_repo": repo, "implementation_revision": implementation,
              "source_revision": revision, "fixture_sha256": run.sha(fixture / "fixture.json"),
              "cases_sha256": case_sha, "input_name": filename, "artifact_sha256": hashes,
              "protocol_sha256": run.sha(HERE / "protocol.md"), "runner_sha256": run.sha(HERE / "launch.py"),
              "stderr_sha256": run.sha(outfile.with_suffix(".stderr"))}
    if status == 0:
        trace = json.loads(candidate_output)
        if trace["ids"] != ids or list(trace["arms"]) != design["arms"]:
            raise ValueError("candidate omitted IDs or fixed arms")
        run.write_frozen(outfile.with_suffix(".json"), candidate_output)
        result["output_sha256"] = run.sha(outfile.with_suffix(".json"))
    run.write_frozen(outfile.with_suffix(".run.json"), (json.dumps(result, indent=2) + "\n").encode())
    if status:
        print(diagnostic.decode(errors="replace"))
    return status


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("key")
    cli.add_argument("fixture", type=Path)
    cli.add_argument("outfile", type=Path)
    args = cli.parse_args()
    raise SystemExit(launch(args.key, args.fixture, args.outfile))
