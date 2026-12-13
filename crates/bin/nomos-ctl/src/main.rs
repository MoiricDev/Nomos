//! Binary entry point for `nomos-ctl`.

use std::process::ExitCode;

fn main() -> ExitCode {
    let cmd = match nomos_ctl::parse_args(std::env::args().skip(1)) {
        Ok(cmd) => cmd,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(2);
        }
    };

    match nomos_ctl::execute(&cmd) {
        Ok(value) => {
            println!("{value}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}
