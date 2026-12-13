"""Build and fit Rust campaign candidates through narrowly mounted offline sandboxes."""

import argparse
from functools import partial
from hashlib import file_digest, sha256
import json
from pathlib import Path
import re
import stat
import subprocess
import tempfile
from time import monotonic_ns

from run import PROGRAM_LIMIT, compile_rust, limits, safe_read, sandbox_argv, toolchain_root, write_new

ARTIFACT_LIMIT = 32 * 1024 * 1024
BINARY_NAME = re.compile(r"[a-z0-9][a-z0-9_-]{0,63}")


def file_hash(path):
    with path.open("rb") as stream:
        return file_digest(stream, "sha256").hexdigest()


def tree_hash(root):
    """Pin a staged source or dependency tree and reject symlinks or special files."""
    root = root.absolute()
    if not stat.S_ISDIR(root.lstat().st_mode):
        raise ValueError("expected a staged directory")
    files = {}
    for path in sorted(root.rglob("*")):
        mode = path.lstat().st_mode
        relative = path.relative_to(root).as_posix()
        if path.name in {".git", ".jj", "target"}:
            raise ValueError("staged inputs must exclude repository metadata and build outputs")
        if stat.S_ISREG(mode):
            files[relative] = file_hash(path)
        elif not stat.S_ISDIR(mode):
            raise ValueError(f"invalid staged path: {relative}")
    if not files:
        raise ValueError("staged directory is empty")
    return sha256(json.dumps(files, sort_keys=True, separators=(",", ":")).encode()).hexdigest()


def capture(argv, timeout, *, compiling):
    with tempfile.TemporaryFile() as stdout, tempfile.TemporaryFile() as stderr:
        started = monotonic_ns()
        status = subprocess.run(argv, stdin=subprocess.DEVNULL, stdout=stdout, stderr=stderr,
                                env={}, preexec_fn=partial(limits, compiling, limit_cpu=False),
                                timeout=timeout).returncode
        elapsed = monotonic_ns() - started
        stdout.seek(0)
        stderr.seek(0)
        output = stdout.read(PROGRAM_LIMIT + 1)
        diagnostic = stderr.read(65_536)
        if status or len(output) > PROGRAM_LIMIT:
            raise ValueError(f"candidate command failed ({status}): {diagnostic.decode(errors='replace')}")
    return output, elapsed


def save_record(output, record):
    write_new(output / "identity.json", (json.dumps(record, sort_keys=True, indent=2) + "\n").encode())


def build(source, vendor, output, binaries, timeout):
    if not binaries or len(set(binaries)) != len(binaries) or not all(BINARY_NAME.fullmatch(x) for x in binaries):
        raise ValueError("build requires distinct approved binary names")
    source_hash = tree_hash(source)
    vendor_hash = tree_hash(vendor) if vendor else None
    lock = file_hash(source / "Cargo.lock")
    toolchain = toolchain_root()
    cargo = toolchain / "bin/cargo"
    rust_flags = ["--sysroot=/rust", "-Clinker-flavor=ld.lld", "-Clinker=/rust/bin/violet-link"]
    environment = {"PATH": "/rust/bin", "HOME": "/out", "RUSTC": "/rust/bin/rustc",
                   "CARGO_HOME": "/out/cargo-home", "CARGO_TARGET_DIR": "/out/target",
                   "CARGO_ENCODED_RUSTFLAGS": "\x1f".join(rust_flags)}
    command = ["/rust/bin/cargo", "build", "--frozen", "--offline", "--release", "--jobs", "2",
               "--manifest-path", "/src/Cargo.toml"]
    paths = [(source.absolute(), "/src"), (cargo, "/rust/bin/cargo")]
    if vendor:
        paths.append((vendor.absolute(), "/vendor"))
        command += ["--config", 'source.crates-io.replace-with="vendored"',
                    "--config", 'source.vendored.directory="/vendor"']
    for name in binaries:
        command += ["--bin", name]
    output.mkdir(mode=0o700)
    with tempfile.TemporaryDirectory(dir=output) as scratch:
        scratch = Path(scratch)
        linker_source = Path(__file__).with_name("campaign_link.rs")
        linker = compile_rust(toolchain, scratch, "violet-link", linker_source)
        linker_hash = file_hash(linker)
        paths.append((linker, "/rust/bin/violet-link"))
        argv = sandbox_argv(command, paths, toolchain, scratch, environment=environment, dev_null=True)
        stdout, elapsed = capture(argv, timeout, compiling=True)
        artifacts = {}
        for name in binaries:
            data = safe_read(scratch / "target/release" / name, PROGRAM_LIMIT)
            path = output / name
            write_new(path, data)
            path.chmod(0o500)
            artifacts[name] = sha256(data).hexdigest()
    if tree_hash(source) != source_hash or (vendor and tree_hash(vendor) != vendor_hash):
        raise ValueError("a staged build input changed while the compiler was running")
    save_record(output, {"phase": "build", "source_sha256": source_hash, "vendor_sha256": vendor_hash,
                         "lock_sha256": lock, "rustc_sha256": file_hash(toolchain / "bin/rustc"),
                         "cargo_sha256": file_hash(cargo), "linker_sha256": linker_hash,
                         "arguments": command, "artifacts": artifacts,
                         "elapsed_ns": elapsed, "stdout_sha256": sha256(stdout).hexdigest()})


def fit(program, training, output, timeout, arguments):
    program_digest = sha256(safe_read(program, PROGRAM_LIMIT)).hexdigest()
    training_digest = sha256(safe_read(training, ARTIFACT_LIMIT)).hexdigest()
    output.mkdir(mode=0o700)
    with tempfile.TemporaryDirectory(dir=output) as scratch:
        scratch = Path(scratch)
        command = ["/candidate/program", "fit", "/train/input.json", "/out/model.json", *arguments]
        argv = sandbox_argv(command, [(program.absolute(), "/candidate/program"),
                                     (training.absolute(), "/train/input.json")], build_output=scratch)
        stats, elapsed = capture(argv, timeout, compiling=False)
        model = safe_read(scratch / "model.json", ARTIFACT_LIMIT)
    if file_hash(training) != training_digest or file_hash(program) != program_digest:
        raise ValueError("a pinned fit input changed during training")
    write_new(output / "model.json", model)
    write_new(output / "fit-output", stats)
    save_record(output, {"phase": "fit", "binary_sha256": program_digest, "train_sha256": training_digest,
                         "model_sha256": sha256(model).hexdigest(), "fit_output_sha256": sha256(stats).hexdigest(),
                         "arguments": command, "elapsed_ns": elapsed})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_subparsers(dest="mode", required=True)
    build_parser = modes.add_parser("build", help="compile reviewed sources with offline vendored dependencies")
    build_parser.add_argument("source", type=Path)
    build_parser.add_argument("output", type=Path)
    build_parser.add_argument("binaries", nargs="+")
    build_parser.add_argument("--vendor", type=Path)
    build_parser.add_argument("--timeout", type=float, default=900)
    fit_parser = modes.add_parser("fit", help="fit one immutable configuration on its allowed training data")
    fit_parser.add_argument("program", type=Path)
    fit_parser.add_argument("training", type=Path)
    fit_parser.add_argument("output", type=Path)
    fit_parser.add_argument("--timeout", type=float, required=True)
    fit_parser.add_argument("--arg", action="append", default=[])
    args = parser.parse_args()
    if not 0 < args.timeout <= 28_800:
        parser.error("timeout must fit the maximum worker allowance")
    if args.mode == "build":
        build(args.source, args.vendor, args.output, args.binaries, args.timeout)
    else:
        fit(args.program, args.training, args.output, args.timeout, args.arg)


if __name__ == "__main__":
    main()
