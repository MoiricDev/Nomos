//! Live online workstation drift evaluator (zero reboot, zero mutations).
//! Reads `/proc/sys/*` and `/sys/block/*` directly into reused buffers with zero silent omissions.

use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::process::{Command, ExitCode};

use crate::deferred;
use crate::parse::{
    extract_bracketed, is_managed_block_dev, normalize_ws, parse_systemd_show_stanzas,
};
use crate::report::{Phase, Report, Status, print_json, print_text};
use crate::spec::{
    DISABLED_SYSTEM_UNITS, ENABLED_SYSTEM_UNITS, EXPECTED_APP_SLICE_MEM_HIGH,
    EXPECTED_RCLONE_SERVICE, EXPECTED_READ_AHEAD_KB, EXPECTED_THP_SHMEM, EXPECTED_TUNED_PROFILE,
    NIX_DAEMON_DROPIN_CONTENT, NIX_DAEMON_DROPIN_PATH, SYSCTL_INVARIANTS,
};

fn read_into<'a>(path: &Path, scratch: &'a mut String) -> Result<&'a str, std::io::Error> {
    scratch.clear();
    File::open(path)?.read_to_string(scratch)?;
    Ok(scratch.trim())
}

fn check_sysctls(
    report: &mut Report,
    path_buf: &mut String,
    scratch: &mut String,
    norm_buf: &mut String,
) {
    for &(key, expected) in SYSCTL_INVARIANTS {
        path_buf.clear();
        path_buf.push_str("/proc/sys/");
        for b in key.bytes() {
            path_buf.push(if b == b'.' { '/' } else { b as char });
        }
        match read_into(Path::new(path_buf.as_str()), scratch) {
            Ok(raw) => {
                normalize_ws(raw, norm_buf);
                report.check_eq(Phase::Online, "sysctl", key, expected, norm_buf.as_str());
            }
            Err(_) => {
                report.record(Phase::Online, Status::Drift, "sysctl", key, expected, "UNREADABLE");
            }
        }
    }
}

fn check_online_storage(report: &mut Report, path_buf: &mut String, scratch: &mut String) {
    match fs::read_dir("/sys/block") {
        Ok(entries) => {
            let mut devs: Vec<String> = entries
                .filter_map(|e| e.ok())
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| is_managed_block_dev(n))
                .collect();
            devs.sort_unstable();
            if devs.is_empty() {
                report.record(Phase::Online, Status::Warn, "storage", "sys.block.devices", "nvme*n*/dm-*", "NONE_FOUND");
            }
            for dev in devs {
                path_buf.clear();
                path_buf.push_str("/sys/block/");
                path_buf.push_str(&dev);
                path_buf.push_str("/queue/read_ahead_kb");
                match read_into(Path::new(path_buf.as_str()), scratch) {
                    Ok(actual) => report.check_eq(
                        Phase::Online,
                        "storage",
                        format!("{dev}.read_ahead_kb"),
                        EXPECTED_READ_AHEAD_KB,
                        actual,
                    ),
                    Err(_) => report.record(
                        Phase::Online,
                        Status::Drift,
                        "storage",
                        format!("{dev}.read_ahead_kb"),
                        EXPECTED_READ_AHEAD_KB,
                        "UNREADABLE",
                    ),
                }
            }
        }
        Err(_) => report.record(Phase::Online, Status::Drift, "storage", "sys.block", "readable", "UNREADABLE"),
    }

    match read_into(Path::new("/sys/kernel/mm/transparent_hugepage/shmem_enabled"), scratch) {
        Ok(raw) => {
            let active = extract_bracketed(raw).unwrap_or(raw);
            report.check_eq(Phase::Online, "storage", "thp.shmem_enabled", EXPECTED_THP_SHMEM, active);
        }
        Err(_) => report.record(Phase::Online, Status::Drift, "storage", "thp.shmem_enabled", EXPECTED_THP_SHMEM, "UNREADABLE"),
    }
}

fn check_systemd_units(report: &mut Report) {
    let mut units: Vec<&str> = Vec::with_capacity(ENABLED_SYSTEM_UNITS.len() + DISABLED_SYSTEM_UNITS.len());
    units.extend_from_slice(ENABLED_SYSTEM_UNITS);
    units.extend_from_slice(DISABLED_SYSTEM_UNITS);

    match Command::new("systemctl")
        .args(["show", "-p", "Id", "-p", "LoadState", "-p", "UnitFileState", "--"])
        .args(&units)
        .output()
    {
        Ok(out) if out.status.success() => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stanzas = parse_systemd_show_stanzas(&stdout);
            for &unit in ENABLED_SYSTEM_UNITS {
                match stanzas.iter().find(|&&(id, _, _)| id == unit) {
                    Some(&(_, load, state)) => {
                        let ok = load == "loaded" && matches!(state, "enabled" | "static");
                        report.record(
                            Phase::Online,
                            if ok { Status::Pass } else { Status::Drift },
                            "daemon",
                            unit,
                            "enabled",
                            if state.is_empty() { load } else { state },
                        );
                    }
                    None => report.record(Phase::Online, Status::Drift, "daemon", unit, "enabled", "MISSING"),
                }
            }
            for &unit in DISABLED_SYSTEM_UNITS {
                match stanzas.iter().find(|&&(id, _, _)| id == unit) {
                    Some(&(_, load, state)) => {
                        let ok = load == "not-found" || matches!(state, "disabled" | "masked");
                        report.record(
                            Phase::Online,
                            if ok { Status::Pass } else { Status::Drift },
                            "daemon",
                            unit,
                            "disabled",
                            if state.is_empty() { load } else { state },
                        );
                    }
                    None => report.record(Phase::Online, Status::Drift, "daemon", unit, "disabled", "MISSING"),
                }
            }
        }
        _ => report.record(Phase::Online, Status::Warn, "daemon", "systemctl.show", "ok", "UNAVAILABLE"),
    }
}

fn check_daemons_and_user(report: &mut Report, scratch: &mut String) {
    match Command::new("tuned-adm").arg("active").output() {
        Ok(out) if out.status.success() => {
            let s = String::from_utf8_lossy(&out.stdout);
            let prof = s.trim().strip_prefix("Current active profile: ").unwrap_or(s.trim());
            report.check_eq(Phase::Online, "daemon", "tuned.profile", EXPECTED_TUNED_PROFILE, prof);
        }
        Ok(_) => report.record(Phase::Online, Status::Warn, "daemon", "tuned.profile", EXPECTED_TUNED_PROFILE, "UNAVAILABLE"),
        Err(_) => report.record(Phase::Online, Status::Warn, "daemon", "tuned.profile", EXPECTED_TUNED_PROFILE, "NOT_INSTALLED"),
    }

    check_systemd_units(report);

    match read_into(Path::new(NIX_DAEMON_DROPIN_PATH), scratch) {
        Ok(actual) => {
            let ok = actual == NIX_DAEMON_DROPIN_CONTENT.trim();
            report.record(
                Phase::Online,
                if ok { Status::Pass } else { Status::Drift },
                "daemon",
                "nix-daemon.dropin",
                "matches-spec",
                if ok { "matches-spec" } else { "content-drift" },
            );
        }
        Err(_) => report.record(Phase::Online, Status::Drift, "daemon", "nix-daemon.dropin", "matches-spec", "missing"),
    }

    match Command::new("systemctl")
        .args(["--user", "show", "app.slice", "-p", "MemoryHigh", "--value"])
        .output()
    {
        Ok(out) if out.status.success() => {
            let val = String::from_utf8_lossy(&out.stdout);
            report.check_eq(Phase::Online, "user", "app.slice.MemoryHigh", EXPECTED_APP_SLICE_MEM_HIGH, val.trim());
        }
        _ => report.record(Phase::Online, Status::Warn, "user", "app.slice.MemoryHigh", EXPECTED_APP_SLICE_MEM_HIGH, "UNAVAILABLE"),
    }

    match Command::new("systemctl")
        .args(["--user", "is-active", EXPECTED_RCLONE_SERVICE])
        .output()
    {
        Ok(out) => {
            let val = String::from_utf8_lossy(&out.stdout);
            let st = val.trim();
            let actual = if st.is_empty() { "inactive" } else { st };
            report.check_eq(Phase::Online, "user", EXPECTED_RCLONE_SERVICE, "active", actual);
        }
        Err(_) => report.record(Phase::Online, Status::Warn, "user", EXPECTED_RCLONE_SERVICE, "active", "UNAVAILABLE"),
    }
}

pub fn run(include_deferred: bool, json: bool) -> ExitCode {
    let mut report = Report::new();
    let mut path_buf = String::with_capacity(128);
    let mut scratch = String::with_capacity(8192);
    let mut norm_buf = String::with_capacity(128);

    check_sysctls(&mut report, &mut path_buf, &mut scratch, &mut norm_buf);
    check_online_storage(&mut report, &mut path_buf, &mut scratch);
    check_daemons_and_user(&mut report, &mut scratch);
    if include_deferred {
        deferred::check(&mut report, &mut path_buf, &mut scratch);
    }

    if json {
        print_json(&report, include_deferred);
    } else {
        print_text(&report, include_deferred);
    }

    let drift = if include_deferred { report.total_drift() } else { report.online_drift };
    if drift > 0 { ExitCode::from(1) } else { ExitCode::SUCCESS }
}
