"""Stage disjoint public Exercism cases with the existing X-25 native harness."""

from argparse import ArgumentParser
from hashlib import sha256
from importlib.util import module_from_spec, spec_from_file_location
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import tomllib

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
HARNESS = ROOT / "experiments/public-models/wsp-rust/exercism.py"
spec = spec_from_file_location("exercism", HARNESS)
exercism = module_from_spec(spec)
spec.loader.exec_module(exercism)

SALT = "violet-capability-atlas-coding-v1:"
CAP = 30
PREVIOUS_EXERCISM = {
    "exercism": "cab4cc0007d1bfefe555ca3489ba44f7c78be80826c021b4d0fdffebebc86afa",
    "exercism-preliminary": "7f6e5eda6e8e5cdbdf0d14e0fc29bc72567c41aa8144a1b34e6e819196d40f04",
}
PREVIOUS_HUMANEVAL = "f0ea354c967d210053651fb3507ed23c3b2274fb1f6d1ee484d858032fa0cc3a"


def digest(data):
    return sha256(data).hexdigest()


def json_bytes(value):
    return (json.dumps(value, ensure_ascii=False, sort_keys=True, allow_nan=False) + "\n").encode()


def checked_rows(path, expected):
    data = path.read_bytes()
    if digest(data) != expected:
        raise ValueError(f"prior cohort digest mismatch: {path}")
    return [json.loads(line) for line in data.splitlines()]


def git(path, *args):
    return subprocess.check_output(["git", "-C", str(path), *args], text=True, timeout=10).strip()


def stage(args):
    exercism.native.worker_required()
    if git(args.upstream, "rev-parse", "HEAD") != exercism.REV or git(args.upstream, "status", "--porcelain"):
        raise ValueError("upstream checkout is not the clean pinned Exercism release")
    old_ids = {
        row["id"].removeprefix("exercism-")
        for cohort, expected in PREVIOUS_EXERCISM.items()
        for row in checked_rows(args.previous_exercism / cohort / "heldout.jsonl", expected)
    }
    prior_sources = set()
    for row in checked_rows(args.previous_humaneval, PREVIOUS_HUMANEVAL):
        data = Path(row["case"]).read_bytes()
        if digest(data) != row["case_sha256"]:
            raise ValueError("retained HumanEvalPack task digest mismatch")
        case = json.loads(data)
        prior_sources.add(exercism.norm(case["prefix"] + case["reference"]))
    args.output.mkdir(mode=0o700)
    (args.output / "grader").mkdir(mode=0o700)
    gathered, keys, audit = [], [], []
    exercises = sorted((args.upstream / "exercises/practice").iterdir(),
                       key=lambda path: (digest((SALT + path.name).encode()), path.name))
    with TemporaryDirectory(prefix="stage-", dir=args.output) as temporary:
        for directory in exercises:
            if len(gathered) == CAP:
                break
            slug = directory.name
            outcome = {"slug": slug}
            audit.append(outcome)
            if slug in old_ids:
                outcome["status"] = "prior_exercism_id"
                continue
            example, manifest = directory / ".meta/example.rs", directory / "Cargo.toml"
            tests = sorted((directory / "tests").glob("*.rs"))
            if not example.is_file() or not manifest.is_file() or len(tests) != 1:
                outcome["status"] = "missing_single_example_or_tests"
                continue
            config = tomllib.loads(manifest.read_text())
            if any(config.get(section) for section in ("dependencies", "dev-dependencies", "build-dependencies")):
                outcome["status"] = "dependencies"
                continue
            source = example.read_text()
            if exercism.norm(source) in prior_sources:
                outcome["status"] = "prior_normalized_source"
                continue
            sites = [(pos, op) for pos, op in exercism.positions(source)
                     if 1 < pos < len(source) - len(op) - 1
                     and source[pos - 1] == source[pos + len(op)] == " "]
            if not sites:
                outcome["status"] = "no_operator_site"
                continue
            position, operator = min(sites, key=lambda point: (digest(f"{SALT}{slug}:{point[0]}".encode()), point[0]))
            test = tests[0].read_text()
            crate = config["package"]["name"].replace("-", "_")
            canonical = exercism.run_case(source, test, crate, args.toolchain, Path(temporary),
                                          f"{len(audit)}-canonical")
            outcome["status"] = canonical
            if canonical != "pass":
                continue
            case_id = "exercism-" + slug
            choices = next(pair for pair in exercism.PAIRS if operator in pair)
            gathered.append({"id": case_id, "prefix": source[:position], "suffix": source[position + len(operator):],
                             "choices": choices})
            keys.append({"id": case_id, "target": operator, "crate": crate, "tests": test,
                         "upstream_example_sha256": digest(source.encode()), "upstream_tests_sha256": digest(test.encode()),
                         "upstream_tests_path": tests[0].relative_to(args.upstream).as_posix()})
    if not gathered:
        raise ValueError("no qualified disjoint fixtures")
    public, grading = b"".join(map(json_bytes, gathered)), b"".join(map(json_bytes, keys))
    (args.output / "cases.jsonl").write_bytes(public)
    (args.output / "grader/key.jsonl").write_bytes(grading)
    (args.output / "grader/qualification.json").write_bytes(json_bytes(audit))
    manifest = {
        "schema": "violet/capability-atlas-coding-cohort/v1",
        "implementation_git_commit": git(ROOT, "rev-parse", "HEAD"),
        "protocol_sha256": digest((HERE / "protocol.md").read_bytes()),
        "upstream_git_commit": exercism.REV,
        "prior_exercism_sha256": PREVIOUS_EXERCISM,
        "prior_humaneval_sha256": PREVIOUS_HUMANEVAL,
        "exclusion_prior_exercism_ids": len(old_ids),
        "exclusion_prior_humaneval_normalized_sources": len(prior_sources),
        "ordered_case_ids": [row["id"] for row in gathered],
        "cases_sha256": digest(public), "grader_sha256": digest(grading),
        "audit_sha256": digest((args.output / "grader/qualification.json").read_bytes()),
    }
    (args.output / "cohort.json").write_bytes(json_bytes(manifest))
    print(f"Staged {len(gathered)} disjoint native cases across {len(audit)} considered exercise directories")


def main():
    parser = ArgumentParser(description=__doc__)
    for key in ("upstream", "previous-exercism", "previous-humaneval", "toolchain", "output"):
        parser.add_argument("--" + key, required=True, type=Path)
    stage(parser.parse_args())


if __name__ == "__main__":
    main()
