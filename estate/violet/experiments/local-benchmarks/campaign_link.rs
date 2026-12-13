// The packaged Rust toolchain supplies LLD. Add the minimal platform inputs for
// a normal Rust executable, and avoid applying PIE flags to proc-macro libraries.
use std::ffi::OsStr;
use std::os::unix::process::CommandExt;
use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let mut lld = Command::new("/rust/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld");
    lld.args(&args).arg("-L/lib64");
    if !args
        .iter()
        .any(|arg| arg == OsStr::new("-shared") || arg == OsStr::new("--shared"))
    {
        lld.args([
            "-pie",
            "--dynamic-linker",
            "/lib64/ld-linux-x86-64.so.2",
            "/lib64/Scrt1.o",
            "/lib64/crti.o",
            "/lib64/crtn.o",
        ]);
    }
    eprintln!("{}", lld.exec());
    ExitCode::FAILURE
}
