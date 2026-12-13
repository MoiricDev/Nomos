"""Replay frozen Qwen responses as whole Rust files without changing their Rust text."""

from argparse import ArgumentParser
from hashlib import sha256
import json
from pathlib import Path
import subprocess

import grade
from grade import offline


def replay(toolchain, output, response, key):
    output.mkdir(mode=0o700)
    code = grade.FENCE.sub("", response["text"], count=1)
    end = grade.FENCE_END.search(code)
    if end is not None:
        code = code[:end.start()]
    tests = key["tests"]
    if not tests.startswith(grade.TEST_MAIN):
        raise ValueError("published Rust assertion header changed")
    # Drop the published stub's closure. The emitted function supplies its own.
    tail = "fn violet_multipl_e_published_checks() {\n" + tests[len(grade.TEST_MAIN):]
    marker = f"violet-published-tests-reached-{grade.digest(tests.encode())[:24]}"
    wrapper = f'\nfn main() {{\n    violet_multipl_e_published_checks();\n    println!("{marker}");\n}}\n'
    program = (code + "\n" + tail + wrapper).encode()
    source = output / "program.rs"
    offline.write_new(source, program)
    artifact = {"id": response["id"], "source_sha256": grade.digest(code.encode()),
                "program_sha256": grade.digest(program)}
    try:
        executable = offline.compile_rust(toolchain, output, "submission", source, timeout=15)
    except (ValueError, subprocess.TimeoutExpired) as exc:
        status = "compile_timeout" if isinstance(exc, subprocess.TimeoutExpired) else "compile_error"
        offline.write_new(output / "compiler.txt", str(exc).encode())
        return artifact | {"compiled": False, "status": status}
    try:
        status, stdout, stderr = offline.sandbox(
            ["/candidate/program"], [(executable, "/candidate/program")], timeout=5)
        offline.write_new(output / "run.stdout", stdout)
        offline.write_new(output / "run.stderr", stderr.encode())
        if status:
            verdict = "test_failure"
        elif stdout.endswith((marker + "\n").encode()):
            verdict = "pass"
        else:
            verdict = "tests_did_not_finish"
    except subprocess.TimeoutExpired:
        verdict = "runtime_timeout"
    except ValueError as exc:
        verdict = "runtime_output_limit"
        offline.write_new(output / "run.stderr", str(exc).encode())
    finally:
        executable.unlink()
    return artifact | {"compiled": True, "status": verdict}


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    cohort = json.loads((grade.HERE / "cohort.json").read_bytes())
    primary = (args.archive / "grade/result.json").read_bytes()
    arm = json.loads(primary)["models"]["qwen-coder-instruct"]
    native_path = args.archive / "qwen-coder-instruct/native-output.jsonl"
    *responses, _ = grade.load(native_path, arm["predictions_sha256"])
    keys = grade.load(args.archive / "cohort/grader/private.jsonl", cohort["grader_sha256"])
    if [row["id"] for row in responses] != cohort["ordered_case_ids"] or [row["id"] for row in keys] != cohort["ordered_case_ids"]:
        raise ValueError("frozen case disagreement")
    revision = subprocess.check_output(["git", "-C", str(grade.ROOT), "rev-parse", "HEAD"], text=True).strip()
    path = Path(__file__).resolve()
    relative = path.relative_to(grade.ROOT).as_posix()
    source = subprocess.check_output(["git", "-C", str(grade.ROOT), "show", f"{revision}:{relative}"])
    if source != path.read_bytes():
        raise ValueError("standalone definition replay source differs from its commit")
    toolchain = offline.toolchain_root()
    compiler = offline.rustc_version(toolchain)
    args.output.mkdir(mode=0o700)
    cases = [replay(toolchain, args.output / row["id"], row, key)
             for row, key in zip(responses, keys, strict=True)]
    result = {"scope": "post hoc source-framing replay of unmodified emitted Qwen Rust definitions",
              "git_commit": revision, "replay_sha256": sha256(source).hexdigest(),
              "primary_result_sha256": sha256(primary).hexdigest(), "predictions_sha256": arm["predictions_sha256"],
              "compiler": compiler, "n": len(cases), "compiled": sum(case["compiled"] for case in cases),
              "pass_at_1": sum(case["status"] == "pass" for case in cases), "cases": cases}
    offline.write_new(args.output / "result.json", (json.dumps(result, indent=2, sort_keys=True) + "\n").encode())
    print({key: result[key] for key in ("n", "compiled", "pass_at_1")})


if __name__ == "__main__":
    main()
