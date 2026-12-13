#![forbid(unsafe_code)]

mod apply;
mod deferred;
mod parse;
mod report;
mod spec;
mod verify;

use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

fn usage() -> ExitCode {
    eprintln!(
        "Usage:\n  \
         blade-ctl verify [--online | --all] [--json]\n  \
         blade-ctl diff [--bundle <path>]\n  \
         blade-ctl apply [--bundle <path>]"
    );
    ExitCode::from(2)
}

fn parse_verify_args(args: &[String]) -> Result<(bool, bool), ExitCode> {
    let mut include_deferred = false;
    let mut online_seen = false;
    let mut json = false;

    for arg in args {
        match arg.as_str() {
            "--online" => {
                if include_deferred {
                    eprintln!("error: --online and --all are mutually exclusive");
                    return Err(usage());
                }
                online_seen = true;
            }
            "--all" => {
                if online_seen {
                    eprintln!("error: --online and --all are mutually exclusive");
                    return Err(usage());
                }
                include_deferred = true;
            }
            "--json" => json = true,
            other => {
                eprintln!("error: unknown flag for verify: {other}");
                return Err(usage());
            }
        }
    }
    Ok((include_deferred, json))
}

fn parse_bundle_args(args: &[String]) -> Result<PathBuf, ExitCode> {
    let mut bundle: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--bundle" => {
                let Some(val) = args.get(i + 1) else {
                    eprintln!("error: --bundle requires a path argument");
                    return Err(usage());
                };
                if bundle.is_some() {
                    eprintln!("error: --bundle specified more than once");
                    return Err(usage());
                }
                bundle = Some(PathBuf::from(val));
                i += 2;
            }
            other => {
                eprintln!("error: unknown flag: {other}");
                return Err(usage());
            }
        }
    }
    if let Some(p) = bundle {
        return Ok(p);
    }
    if let Some(val) = env::var("BLADE_SYSTEM_BUNDLE").ok().filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(val));
    }
    eprintln!("error: missing --bundle <path> (or BLADE_SYSTEM_BUNDLE)");
    Err(usage())
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        return usage();
    };
    let rest = &args[1..];

    match cmd {
        "verify" => match parse_verify_args(rest) {
            Ok((include_deferred, json)) => verify::run(include_deferred, json),
            Err(code) => code,
        },
        "diff" => match parse_bundle_args(rest) {
            Ok(bundle) => apply::run(&bundle, false),
            Err(code) => code,
        },
        "apply" => match parse_bundle_args(rest) {
            Ok(bundle) => apply::run(&bundle, true),
            Err(code) => code,
        },
        other => {
            eprintln!("error: unknown command: {other}");
            usage()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|x| (*x).to_string()).collect()
    }

    #[test]
    fn rejects_unknown_apply_flags() {
        assert!(parse_bundle_args(&s(&["--dry-run", "--bundle", "/tmp"])).is_err());
        assert!(parse_bundle_args(&s(&["--bundle"])).is_err());
        assert!(parse_bundle_args(&s(&["--bundle", "/a", "--bundle", "/b"])).is_err());
        assert_eq!(parse_bundle_args(&s(&["--bundle", "/tmp"])).ok(), Some(PathBuf::from("/tmp")));
    }

    #[test]
    fn validates_verify_flags() {
        assert_eq!(parse_verify_args(&s(&[])).ok(), Some((false, false)));
        assert_eq!(parse_verify_args(&s(&["--online", "--json"])).ok(), Some((false, true)));
        assert_eq!(parse_verify_args(&s(&["--all"])).ok(), Some((true, false)));
        assert!(parse_verify_args(&s(&["--online", "--all"])).is_err());
        assert!(parse_verify_args(&s(&["--bogus"])).is_err());
    }
}
