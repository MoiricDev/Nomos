"""Compile, run and score small Rust submissions in separate offline sandboxes."""
import argparse
from hashlib import sha256
import json
import os
from functools import partial
from pathlib import Path
import resource
import socket
import stat
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
BWRAP = "/usr/bin/bwrap"
RUST = "1.100.0"
TARGET = "x86_64-unknown-linux-gnu"
TASKS = ("graph-reachability", "rust-streak")
RUNTIME_LIBS = ("ld-linux-x86-64.so.2", "libc.so.6", "libgcc_s.so.1", "libm.so.6")
BUILD_LIBS = RUNTIME_LIBS + ("libdl.so.2", "libpthread.so.0", "librt.so.1", "libz.so.1",
                             "Scrt1.o", "crti.o", "crtn.o", "libutil.a", "librt.a",
                             "libpthread.a", "libdl.a")
SOURCE_LIMIT = 1024 * 1024
PROGRAM_LIMIT = 16 * 1024 * 1024
PREDICTION_LIMIT = 128 * 1024


def digest(data):
    return sha256(data).hexdigest()


def write_new(path, data):
    with path.open("xb") as stream:
        stream.write(data)
    path.chmod(0o400)


def safe_read(path, limit):
    """Read only bounded regular files from paths a candidate supplied or could write."""
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(fd, "rb") as stream:
        metadata = os.fstat(stream.fileno())
        if not stat.S_ISREG(metadata.st_mode) or metadata.st_size > limit:
            raise ValueError(f"invalid artifact size or type: {path.name}")
        data = stream.read(limit + 1)
    if len(data) > limit:
        raise ValueError(f"artifact exceeds its size limit: {path.name}")
    return data


def limits(compiling, *, limit_cpu=True):
    resource.setrlimit(resource.RLIMIT_FSIZE, (PROGRAM_LIMIT, PROGRAM_LIMIT))
    resource.setrlimit(resource.RLIMIT_NOFILE, (64, 64))
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
    if limit_cpu:
        cpu_seconds = 25 if compiling else 4
        resource.setrlimit(resource.RLIMIT_CPU, (cpu_seconds, cpu_seconds))


def readonly(paths):
    return [arg for source, target in paths for arg in ("--ro-bind", str(source), target)]


def sandbox_argv(command, paths, toolchain=None, build_output=None, *, environment=None, dev_null=False):
    libs = BUILD_LIBS if toolchain else RUNTIME_LIBS
    mounts = [(Path("/usr/lib64") / lib, "/lib64/" + lib) for lib in libs]
    if toolchain:
        mounts.extend([(toolchain / "bin/rustc", "/rust/bin/rustc"),
                       (toolchain / "lib", "/rust/lib")])
        for alias, library in (("libgcc_s.so", "libgcc_s.so.1"),
                               ("libc.so", "libc.so.6"), ("libm.so", "libm.so.6")):
            mounts.append((Path("/usr/lib64") / library, "/lib64/" + alias))
    argv = [BWRAP, "--unshare-all", "--unshare-user", "--disable-userns", "--new-session", "--die-with-parent",
            "--clearenv", "--cap-drop", "ALL", "--setenv", "LANG", "C",
            "--setenv", "TMPDIR", "/out"]
    if toolchain:
        argv += ["--setenv", "LD_LIBRARY_PATH", "/rust/lib"]
    for name, value in (environment or {}).items():
        argv += ["--setenv", name, value]
    if dev_null:
        argv += ["--dev-bind", "/dev/null", "/dev/null"]
    argv += readonly(mounts + paths)
    if build_output is None:
        argv += ["--size", str(PROGRAM_LIMIT), "--tmpfs", "/out"]
    else:
        argv += ["--bind", str(build_output), "/out"]
    return argv + ["--remount-ro", "/", "--chdir", "/out", "--", *command]


def sandbox(command, paths, stdin=None, toolchain=None, build_output=None, timeout=None):
    argv = sandbox_argv(command, paths, toolchain, build_output)
    if timeout is None:
        timeout = 30 if toolchain else 5

    with tempfile.TemporaryFile() as stdout, tempfile.TemporaryFile() as stderr:
        result = subprocess.run(argv, input=stdin or b"", stdout=stdout, stderr=stderr,
                                env={}, preexec_fn=partial(limits, toolchain is not None),
                                timeout=timeout)
        stdout.seek(0)
        stderr.seek(0)
        output = stdout.read(PREDICTION_LIMIT + 1)
        if len(output) > PREDICTION_LIMIT:
            raise ValueError("prediction exceeds size limit")
        diagnostics = stderr.read(4096).decode(errors="replace").strip()
    return result.returncode, output, diagnostics


def toolchain_root():
    # Discover only the preinstalled, versioned rustup toolchain. rustc never runs via rustup.
    rustup = Path.home() / ".cargo/bin/rustup"
    if not rustup.is_file():
        rustup = Path("/usr/bin/rustup")
    executable = subprocess.check_output([str(rustup), "which", "--toolchain", RUST, "rustc"],
                                         text=True, timeout=5).strip()
    root = Path(executable).parent.parent.resolve(strict=True)
    if root.name != f"{RUST}-{TARGET}":
        raise ValueError(f"unexpected rustc installation: {root.name}")
    return root


def rustc_version(root):
    status, stdout, errors = sandbox(["/rust/bin/rustc", "--version", "--verbose"], [],
                                     toolchain=root)
    version = stdout.decode().splitlines()
    if (status != 0 or not version or f"release: {RUST}" not in version
            or f"host: {TARGET}" not in version):
        raise ValueError(f"unexpected sandboxed rustc version ({status}): {errors or version}")
    return version[0]


def compile_rust(root, scratch, name, main_source, answer=None, timeout=None):
    # Link directly with the pinned toolchain's lld using only the glibc startup objects
    # and libraries it needs. The sandbox never receives host gcc, a shell or an SDK.
    linker = f"/rust/lib/rustlib/{TARGET}/bin/rust-lld"
    command = ["/rust/bin/rustc", "--edition=2024", f"--target={TARGET}", "--sysroot=/rust",
               "-C", "linker-flavor=ld.lld", "-C", f"linker={linker}", "-C",
               "link-args=-pie --dynamic-linker /lib64/ld-linux-x86-64.so.2 "
               "/lib64/Scrt1.o /lib64/crti.o -L/lib64 /lib64/crtn.o",
               "/build/main.rs", "-o", "/out/program"]
    mounts = [(main_source, "/build/main.rs")]
    if answer is not None:
        mounts.append((answer, "/candidate/answer.rs"))

    with tempfile.TemporaryDirectory(dir=scratch) as raw:
        status, _, errors = sandbox(command, mounts, toolchain=root, build_output=Path(raw),
                                    timeout=timeout)
        if status != 0:
            raise ValueError(f"{name} compilation failed ({status}): {errors}")
        program = safe_read(Path(raw) / "program", PROGRAM_LIMIT)
    executable = scratch / name
    write_new(executable, program)
    executable.chmod(0o500)
    return executable


def run_candidate(program, input_bytes, timeout=None):
    status, output, errors = sandbox(["/candidate/program"], [(program, "/candidate/program")],
                                     stdin=input_bytes, timeout=timeout)
    if status != 0:
        raise ValueError(f"candidate execution failed ({status}): {errors}")
    return output


def stage(scratch, source, name, limit=SOURCE_LIMIT):
    path = scratch / name
    write_new(path, safe_read(source, limit))
    return path


def run_score(compiler, scratch, scorer, prediction_path, expected, frozen):
    if digest(prediction_path.read_bytes()) != frozen:
        raise ValueError("frozen prediction digest changed before grading")
    program = compile_rust(compiler, scratch, "scorer", scorer)
    status, output, errors = sandbox(["/score/program"], [
        (program, "/score/program"), (prediction_path, "/score/prediction"),
        (expected, "/score/expected"),
    ])
    if digest(prediction_path.read_bytes()) != frozen:
        raise ValueError("frozen prediction digest changed during grading")
    if (status, output) not in [(0, b"match\n"), (1, b"mismatch\n")]:
        raise ValueError(f"scorer execution failed ({status}): {errors}")
    return output.decode().strip()


def assess(compiler, scratch, result, task, submission):
    task_files = HERE / "tasks" / task
    answer = stage(scratch, submission, "answer.rs")
    harness = stage(scratch, task_files / "harness.rs", "harness.rs")
    scorer = stage(scratch, HERE / "scorer.rs", "scorer.rs")
    input_data = safe_read(task_files / "input.txt", SOURCE_LIMIT)
    expected = stage(scratch, task_files / "expected.txt", "expected.txt")
    program = compile_rust(compiler, scratch, "candidate", harness, answer)
    prediction = run_candidate(program, input_data)

    frozen = digest(prediction)
    prediction_name = f"prediction-{frozen}.txt"
    prediction_path = result / prediction_name
    write_new(prediction_path, prediction)
    write_new(result / "prediction.sha256", f"{frozen}  {prediction_name}\n".encode())
    verdict = run_score(compiler, scratch, scorer, prediction_path, expected, frozen)
    return {
        "task": task,
        "verdict": verdict,
        "toolchain": RUST,
        "runner_sha256": digest(Path(__file__).read_bytes()),
        "edition": 2024,
        "target": TARGET,
        "network": "private network namespace",
        "candidate_sha256": digest(answer.read_bytes()),
        "harness_sha256": digest(harness.read_bytes()),
        "input_sha256": digest(input_data),
        "scorer_sha256": digest(scorer.read_bytes()),
        "expected_sha256": digest(expected.read_bytes()),
        "prediction_sha256": frozen,
    }


def boundary_probe(compiler, scratch):
    home = None
    repository = None
    try:
        home = tempfile.NamedTemporaryFile(dir=Path.home(), prefix=".violet-sandbox-probe.")
        repository = tempfile.NamedTemporaryFile(dir=HERE, prefix=".sandbox-probe.")
        grader = scratch / "private-grader-sentinel"
        write_new(grader, b"offline probe marker\n")
        for sentinel in (home, repository):
            sentinel.write(b"offline probe marker\n")
            sentinel.flush()
        env_key = "VIOLET_HOST_SENTINEL"
        previous = os.environ.get(env_key)
        os.environ[env_key] = "offline probe marker"
        try:
            program = compile_rust(compiler, scratch, "probe", HERE / "probe.rs")
            with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as listener:
                listener.bind(("127.0.0.1", 0))
                listener.listen()
                address, port = listener.getsockname()
                # Verify the endpoint is reachable on the host while the sandbox probes it.
                with socket.create_connection((address, port), timeout=1):
                    listener.accept()[0].close()
                paths = [home.name, repository.name, str(grader), "/score/expected",
                         "/score/program", "/candidate/answer.rs", "/proc/self/environ"]
                probe_input = "\n".join([address, str(port), *paths]) + "\n"
                actual = run_candidate(program, probe_input.encode())
                if actual != b"isolated\n":
                    raise ValueError("unexpected sandbox probe result")
        finally:
            if previous is None:
                os.environ.pop(env_key)
            else:
                os.environ[env_key] = previous
    finally:
        for sentinel in (home, repository):
            if sentinel is not None:
                sentinel.close()


def record_result(result, receipt):
    write_new(result / "result.json", (json.dumps(receipt, indent=2) + "\n").encode())


def replay(compiler, scratch, result, version):
    boundary_probe(compiler, scratch)
    checks = []
    for task in TASKS:
        predicted = {}
        for label, expected in (("reference", "match"), ("replay", "match"), ("control", "mismatch")):
            folder = result / f"{task}-{label}"
            folder.mkdir()
            work = scratch / folder.name
            work.mkdir()
            source = HERE / "tasks" / task / ("control.rs" if label == "control" else "reference.rs")
            receipt = assess(compiler, work, folder, task, source)
            record_result(folder, receipt)
            if receipt["verdict"] != expected:
                raise ValueError(f"{task} {label} did not produce {expected}")
            predicted[label] = receipt["prediction_sha256"]
        if predicted["reference"] != predicted["replay"]:
            raise ValueError(f"{task} reference replay changed its prediction")
        checks.append({"task": task, "reference": "match", "replay": "identical",
                       "control": "mismatch", "prediction_sha256": predicted["reference"]})
    record_result(result, {"scope": "public-development-fixtures", "rustc": version,
                           "runner_sha256": digest(Path(__file__).read_bytes()),
                           "probe_sha256": digest((HERE / "probe.rs").read_bytes()),
                           "boundary_probe": "passed", "tasks": checks})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="mode", required=True)
    assess_parser = commands.add_parser("assess")
    assess_parser.add_argument("task", choices=TASKS)
    assess_parser.add_argument("submission", type=Path)
    assess_parser.add_argument("result", type=Path, help="new directory for frozen results")
    replay_parser = commands.add_parser("replay")
    replay_parser.add_argument("result", type=Path, help="new directory for frozen results")
    args = parser.parse_args()

    groups = Path("/proc/self/cgroup").read_text().splitlines()
    if not any(group.startswith("0::/") and group.endswith("/violet-research.service") for group in groups):
        parser.error("run with workflow/run-offline inside Violet's bounded CPU worker")
    try:
        args.result.mkdir(mode=0o700, parents=True)
        compiler = toolchain_root()
        version = rustc_version(compiler)
        with tempfile.TemporaryDirectory(prefix="violet-offline-") as work:
            scratch = Path(work)
            if args.mode == "replay":
                replay(compiler, scratch, args.result, version)
            else:
                receipt = assess(compiler, scratch, args.result, args.task, args.submission)
                record_result(args.result, {**receipt, "rustc": version,
                                            "scope": "public-development-fixtures"})
                return int(receipt["verdict"] != "match")
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        parser.exit(2, f"{parser.prog}: {error}\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
