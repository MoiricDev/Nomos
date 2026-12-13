#![forbid(unsafe_code)]
//! Standalone `metron-jail` trampoline binary delegating to upstream `metron-sandbox`.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    metron_sandbox::trampoline::run_from_args(&args)
}
