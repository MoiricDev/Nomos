use super::*;

#[test]
fn usage_parser_requires_all_three_unique_telemetry_values() {
    let raw =
        "Current balance: 1431.92 compute units\nUsage rate: 0.00/hr\nActive assignments: 0\n";
    assert_eq!(
        parse_usage(raw).unwrap(),
        Usage {
            balance: 143_192,
            rate: 0,
            active: 0
        }
    );
    assert!(parse_usage(&format!("{raw}Usage rate: 0.10/hr")).is_err());
    assert!(parse_usage(&raw.replace("0.00", "NaN")).is_err());
}

#[test]
fn fake_colab_queries_refuse_an_untracked_session() {
    let test = |script| Colab {
        config: PathBuf::from("/dev/null"),
        executable: "/usr/bin/sh",
        prefix: script,
        cwd: Path::new("/tmp"),
    };
    let idle = "case \"$3\" in sessions) printf '%s\\n' '[colab-rs] No active sessions found on server.';; usage) printf '%s\\n' 'Current balance: 100.11 compute units' 'Usage rate: 0.00/hr' 'Active assignments: 0';; esac";
    let idle_args = ["-c", idle, "fake"];
    assert_eq!(test(&idle_args).idle().unwrap().balance, 10_011);
    let orphan = "printf '%s\\n' '[?] unrelated | Hardware: L4'";
    let orphan_args = ["-c", orphan, "fake"];
    assert!(test(&orphan_args).idle().is_err());
}

#[test]
fn watchdog_escalates_when_the_launcher_ignores_interrupt() {
    let run = Colab {
        config: PathBuf::from("/dev/null"),
        executable: "/usr/bin/sh",
        prefix: &["-c", "trap '' INT; while :; do sleep 3; done", "fake"],
        cwd: Path::new("/tmp"),
    };
    let started = Instant::now();
    let outcome = run.timed(1, 1).output().unwrap();
    assert!(!outcome.status.success());
    assert!(started.elapsed() < Duration::from_secs(10));
}
