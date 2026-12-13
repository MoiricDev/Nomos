//! Online-only, zero-workload-disruption system bundle diff & applier.
//! Ordering invariant: `tuned-adm` switches BEFORE managed `sysctl --load` and sysfs `read_ahead_kb`
//! writes so `tuned` profile unwinds can never clobber workstation overrides.
//! Never restarts `nix-daemon`, never runs `udevadm trigger`, never runs global `sysctl --system`.

use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use crate::parse::is_managed_block_dev;
use crate::spec::{
    DISABLED_SYSTEM_UNITS, EXPECTED_READ_AHEAD_KB, EXPECTED_TUNED_PROFILE, MANAGED_SYSTEM_FILES,
};

fn run_sudo<I, S>(args: I) -> bool
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    Command::new("sudo")
        .args(args)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn current_tuned_profile() -> Option<String> {
    let out = Command::new("tuned-adm").arg("active").output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout);
    let prof = s
        .trim()
        .strip_prefix("Current active profile: ")
        .unwrap_or(s.trim());
    Some(prof.to_string())
}

fn unit_needs_disable(unit: &str) -> bool {
    let Ok(out) = Command::new("systemctl")
        .args([
            "show",
            "-p",
            "LoadState",
            "-p",
            "UnitFileState",
            "-p",
            "ActiveState",
            "--",
            unit,
        ])
        .output()
    else {
        return true;
    };
    if !out.status.success() {
        return true;
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut load = "";
    let mut file_state = "";
    let mut active = "";
    for line in stdout.lines() {
        if let Some(v) = line.strip_prefix("LoadState=") {
            load = v.trim();
        } else if let Some(v) = line.strip_prefix("UnitFileState=") {
            file_state = v.trim();
        } else if let Some(v) = line.strip_prefix("ActiveState=") {
            active = v.trim();
        }
    }
    if load == "not-found" {
        return false;
    }
    !(matches!(file_state, "disabled" | "masked") && active != "active")
}

/// Applies `read_ahead_kb` directly via sysfs without synthesizing block uevents.
fn apply_block_readahead_online() -> bool {
    let Ok(entries) = fs::read_dir("/sys/block") else {
        eprintln!("error: unable to read /sys/block");
        return false;
    };
    let mut devs: Vec<String> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| is_managed_block_dev(n))
        .collect();
    devs.sort_unstable();

    let mut all_ok = true;
    let payload = format!("{EXPECTED_READ_AHEAD_KB}\n");
    for dev in devs {
        let sysfs_path = format!("/sys/block/{dev}/queue/read_ahead_kb");
        let Ok(mut child) = Command::new("sudo")
            .args(["tee", &sysfs_path])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
        else {
            eprintln!("error: failed to spawn sudo tee for {sysfs_path}");
            all_ok = false;
            continue;
        };
        if child
            .stdin
            .take()
            .is_some_and(|mut stdin| stdin.write_all(payload.as_bytes()).is_err())
        {
            all_ok = false;
        }
        if !child.wait().map(|s| s.success()).unwrap_or(false) {
            eprintln!("error: failed writing {sysfs_path}");
            all_ok = false;
        }
    }
    all_ok
}

pub fn run(bundle: &Path, apply: bool) -> ExitCode {
    let mut changed: Vec<(&str, PathBuf, PathBuf)> = Vec::new();

    for &rel in MANAGED_SYSTEM_FILES {
        let src = bundle.join(rel);
        let dst = PathBuf::from("/").join(rel);

        let Ok(src_bytes) = fs::read(&src) else {
            eprintln!("error: missing bundle file {}", src.display());
            return ExitCode::from(2);
        };

        match fs::read(&dst) {
            Ok(dst_bytes) if dst_bytes == src_bytes => {
                println!("[UNCHANGED] {}", dst.display());
            }
            Ok(_) => {
                println!("[MODIFIED]  {}", dst.display());
                changed.push((rel, src, dst));
            }
            Err(_) => {
                println!("[NEW]       {}", dst.display());
                changed.push((rel, src, dst));
            }
        }
    }

    if !apply {
        println!(
            "\nDry-run complete ({} file(s) differ). Run `blade-ctl apply --bundle {}` to apply online.",
            changed.len(),
            bundle.display()
        );
        return ExitCode::SUCCESS;
    }

    let mut failed = false;

    // 1. Switch tuned profile FIRST so its profile unwind never clobbers our sysctls/read_ahead_kb
    let mut tuned_switched = false;
    if current_tuned_profile().as_deref() != Some(EXPECTED_TUNED_PROFILE) {
        if run_sudo(["tuned-adm", "profile", EXPECTED_TUNED_PROFILE]) {
            tuned_switched = true;
        } else {
            eprintln!("error: tuned-adm profile {EXPECTED_TUNED_PROFILE} failed");
            failed = true;
        }
    }

    // 2. Install only changed managed files
    let mut changed_sysctls: Vec<PathBuf> = Vec::new();
    let mut udev_changed = false;
    let mut tmpfiles_changed = false;
    let mut nix_dropin_changed = false;

    for (rel, src, dst) in &changed {
        if !run_sudo([
            OsStr::new("install"),
            OsStr::new("-D"),
            OsStr::new("-m"),
            OsStr::new("0644"),
            src.as_os_str(),
            dst.as_os_str(),
        ]) {
            eprintln!("error: failed installing {}", dst.display());
            return ExitCode::from(1);
        }
        if rel.starts_with("etc/sysctl.d/") {
            changed_sysctls.push(dst.clone());
        } else if rel.starts_with("etc/udev/rules.d/") {
            udev_changed = true;
        } else if rel.starts_with("etc/tmpfiles.d/") {
            tmpfiles_changed = true;
        } else if rel.starts_with("etc/systemd/system/nix-daemon.service.d/") {
            nix_dropin_changed = true;
        }
    }

    // 3. Re-apply managed sysctls AFTER tuned switch (force-reload all managed sysctls if tuned switched)
    let sysctls_to_load: Vec<PathBuf> = if tuned_switched {
        MANAGED_SYSTEM_FILES
            .iter()
            .filter(|rel| rel.starts_with("etc/sysctl.d/"))
            .map(|rel| PathBuf::from("/").join(rel))
            .collect()
    } else {
        changed_sysctls
    };
    for path in &sysctls_to_load {
        if !run_sudo([OsStr::new("sysctl"), OsStr::new("--load"), path.as_os_str()]) {
            eprintln!("error: sysctl --load failed for {}", path.display());
            failed = true;
        }
    }

    // 4. Reload udev rules & write read_ahead_kb directly AFTER tuned switch
    if udev_changed && !run_sudo(["udevadm", "control", "--reload-rules"]) {
        eprintln!("error: udevadm control --reload-rules failed");
        failed = true;
    }
    if (udev_changed || tuned_switched) && !apply_block_readahead_online() {
        failed = true;
    }

    if tmpfiles_changed
        && !run_sudo(["systemd-tmpfiles", "--create", "/etc/tmpfiles.d/thp-shmem.conf"])
    {
        eprintln!("error: systemd-tmpfiles failed");
        failed = true;
    }

    // 5. Apply nix-daemon limits online WITHOUT restarting nix-daemon.service
    if nix_dropin_changed {
        if !run_sudo(["systemctl", "daemon-reload"]) {
            eprintln!("error: systemctl daemon-reload failed");
            failed = true;
        }
        if !run_sudo([
            "systemctl",
            "set-property",
            "nix-daemon.service",
            "CPUWeight=25",
            "IOWeight=20",
            "MemoryHigh=16G",
        ]) {
            eprintln!("error: systemctl set-property nix-daemon.service failed");
            failed = true;
        }
    }

    // 6. Idempotently disable unwanted units (skip if not-found or already disabled & inactive)
    for &unit in DISABLED_SYSTEM_UNITS {
        if unit_needs_disable(unit) && !run_sudo(["systemctl", "disable", "--now", unit]) {
            eprintln!("error: failed disabling {unit}");
            failed = true;
        }
    }

    if failed {
        eprintln!("\nApply finished with errors. Inspect output above.");
        return ExitCode::from(1);
    }

    println!("\nOnline apply complete (zero service restarts, zero reboots). Run `blade-ctl verify --online` to confirm.");
    ExitCode::SUCCESS
}
