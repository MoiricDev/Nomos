"""Score independently reconstructed Rust programs against published assertions."""

from argparse import ArgumentParser
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import re
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(ROOT / "experiments/local-benchmarks"))
import run as offline

MODELS = ("qwen-coder-instruct", "opendcoder")
FENCE = re.compile(r"\A[ \t\r\n]*```(?:rust)?[ \t]*\r?\n")
FENCE_END = re.compile(r"^[ \t]*```[ \t]*\r?$", re.M)
TEST_MAIN = "}\n\nfn main() {\n"


def digest(data):
    return sha256(data).hexdigest()


def load(path, expected=None):
    data = path.read_bytes()
    if expected is not None and digest(data) != expected:
        raise ValueError(f"frozen source changed: {path.name}")
    return [json.loads(line) for line in data.splitlines()]


def body_from(text, stop):
    body = FENCE.sub("", text, count=1)
    stop_index = body.find(stop)
    fence_end = FENCE_END.search(body)
    bounds = [len(body), stop_index if stop_index >= 0 else len(body),
              fence_end.start() if fence_end else len(body)]
    return body[:min(bounds)]


def assemble(prompt, tests, body):
    if not tests.startswith(TEST_MAIN):
        raise ValueError("unexpected published main header")
    marker = f"violet-published-tests-reached-{digest(tests.encode())[:24]}"
    renamed = "}\n\nfn violet_multipl_e_published_checks() {\n" + tests[len(TEST_MAIN):]
    wrapper = f'\nfn main() {{\n    violet_multipl_e_published_checks();\n    println!("{marker}");\n}}\n'
    return (prompt + body + "\n" + renamed + wrapper).encode(), (marker + "\n").encode()


def assess(toolchain, folder, question, key, native):
    body = body_from(native["text"], key["stop_tokens"][0])
    folder.mkdir()
    result = {"id": question["id"], "prompt_tokens": native["prompt_tokens"],
              "generated_tokens": len(native["generated_token_ids"]), "remaining_masks": native["remaining_masks"],
              "generate_decode_ns": native["generate_decode_ns"], "body_sha256": digest(body.encode())}
    if not body.strip():
        return result | {"status": "empty_body", "compiled": False}
    program, witness = assemble(question["prompt"], key["tests"], body)
    source = folder / "program.rs"
    offline.write_new(source, program)
    result["program_sha256"] = digest(program)
    try:
        executable = offline.compile_rust(toolchain, folder, "submission", source, timeout=15)
    except (ValueError, subprocess.TimeoutExpired) as exc:
        status = "compile_timeout" if isinstance(exc, subprocess.TimeoutExpired) else "compile_error"
        offline.write_new(folder / "compiler.txt", str(exc).encode())
        return result | {"status": status, "compiled": False}
    try:
        code, out, stderr = offline.sandbox(["/candidate/program"], [(executable, "/candidate/program")], timeout=5)
        offline.write_new(folder / "run.stdout", out)
        offline.write_new(folder / "run.stderr", stderr.encode())
        if code:
            status = "test_failure"
        elif not out.endswith(witness):
            status = "tests_did_not_finish"
        else:
            status = "pass"
    except subprocess.TimeoutExpired:
        status, code = "runtime_timeout", None
    except ValueError as exc:
        status, code = "runtime_output_limit", None
        offline.write_new(folder / "run.stderr", str(exc).encode())
    finally:
        executable.unlink()
    return result | {"status": status, "compiled": True, "exit_code": code}


def main():
    parser = ArgumentParser(description=__doc__)
    for name in ("archive", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    archive = args.archive
    cohort_path = HERE / "cohort.json"
    cohort = json.loads(cohort_path.read_bytes())
    public = load(archive / "cohort/public.jsonl", cohort["public_sha256"])
    private = load(archive / "cohort/grader/private.jsonl", cohort["grader_sha256"])
    if [row["id"] for row in public] != cohort["ordered_case_ids"] or [row["id"] for row in private] != cohort["ordered_case_ids"]:
        raise ValueError("frozen case order disagreement")
    for row, key, identity in zip(public, private, cohort["cases"], strict=True):
        if (row["id"] != identity["id"] or digest(row["prompt"].encode()) != identity["prompt_sha256"]
                or digest(key["tests"].encode()) != identity["tests_sha256"] or key["stop_tokens"] != ["\n}"]):
            raise ValueError("mismatch in upstream source field")
    source_revision = subprocess.check_output(["git", "-C", str(ROOT), "rev-parse", "HEAD"], text=True).strip()
    grader_name = Path(__file__).resolve().relative_to(ROOT).as_posix()
    git_content = subprocess.check_output(["git", "-C", str(ROOT), "show", f"{source_revision}:{grader_name}"])
    if git_content != Path(__file__).read_bytes():
        raise ValueError("grader source was not frozen before execution")
    toolchain = offline.toolchain_root()
    compiler = offline.rustc_version(toolchain)
    args.output.mkdir(mode=0o700)
    result = {"schema": "violet/rust-generation-diagnostic/v1", "grading_git_commit": source_revision,
              "grade_sha256": digest(git_content), "sandbox_sha256": digest(Path(offline.__file__).read_bytes()),
              "cohort_sha256": digest(cohort_path.read_bytes()), "dataset_sha256": cohort["dataset_sha256"],
              "dataset_revision": cohort["dataset_revision"], "public_sha256": cohort["public_sha256"],
              "grader_sha256": cohort["grader_sha256"], "compiler": compiler, "n": len(public), "models": {}}
    for model in MODELS:
        receipts = archive / model
        receipt_bytes = (receipts / "receipt.json").read_bytes()
        receipt = json.loads(receipt_bytes)
        *predictions, footer = load(receipts / "native-output.jsonl", receipt["predictions_sha256"])
        if ([row["id"] for row in predictions] != cohort["ordered_case_ids"]
                or receipt["sources_sha256"][grader_name] != digest(git_content)
                or receipt["public_sha256"] != cohort["public_sha256"] or footer["readback"] != receipt["readback"]
                or receipt["readback"]["model"] != model):
            raise ValueError("native predictions are missing or came from a different freeze")
        folder = args.output / model
        folder.mkdir(mode=0o700)
        cases = [assess(toolchain, folder / row["id"], row, key, prediction)
                 for row, key, prediction in zip(public, private, predictions, strict=True)]
        counts = Counter(case["status"] for case in cases)
        result["models"][model] = {"n": len(cases), "compiled": sum(case["compiled"] for case in cases),
                                  "pass_at_1": counts["pass"], "statuses": dict(counts), "cases": cases,
                                  "candidate_git_commit": receipt["git_commit"],
                                  "candidate_receipt_sha256": digest(receipt_bytes),
                                  "predictions_sha256": receipt["predictions_sha256"], "checkpoint": receipt["checkpoint"],
                                  "decoder": receipt["decoder"], "sandbox_seconds": receipt["sandbox_seconds_including_load"]}
    offline.write_new(args.output / "result.json", (json.dumps(result, indent=2, sort_keys=True) + "\n").encode())
    print({name: (entry["pass_at_1"], entry["compiled"], entry["n"]) for name, entry in result["models"].items()})


if __name__ == "__main__":
    main()
