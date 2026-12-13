//! Reboot/maintenance-deferred invariant checks (`blade-ctl verify --all`).
//! Read-only; never mutates mounts, fstab, or OS packages.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use crate::parse::{
    kernel_version_at_least, parse_mount_field, parse_os_release_version_id,
};
use crate::report::{Phase, Report, Status};
use crate::spec::{
    DEFERRED_DATA_BLOCK_DEV, DEFERRED_DATA_FSTYPE, DEFERRED_DATA_MOUNT,
    DEFERRED_DATA_SECTOR_BYTES, DEFERRED_FEDORA_VERSION, DEFERRED_FSTAB_NOATIME_MOUNTS,
    DEFERRED_MIN_KERNEL,
};

fn read_into<'a>(path: &Path, scratch: &'a mut String) -> Result<&'a str, std::io::Error> {
    scratch.clear();
    File::open(path)?.read_to_string(scratch)?;
    Ok(scratch.trim())
}

pub fn check(report: &mut Report, path_buf: &mut String, scratch: &mut String) {
    match read_into(Path::new("/etc/fstab"), scratch) {
        Ok(fstab) => {
            for &mp in DEFERRED_FSTAB_NOATIME_MOUNTS {
                let opts = parse_mount_field(fstab, mp, 3).unwrap_or("missing");
                let ok = opts.split(',').any(|o| o == "noatime");
                report.check_eq(
                    Phase::Deferred,
                    "fstab",
                    format!("fstab.{mp}.noatime"),
                    "noatime",
                    if ok { "noatime" } else { opts },
                );
            }
        }
        Err(_) => report.record(
            Phase::Deferred,
            Status::Drift,
            "fstab",
            "/etc/fstab",
            "readable",
            "UNREADABLE",
        ),
    }

    match read_into(Path::new("/proc/mounts"), scratch) {
        Ok(mounts) => {
            let fstype = parse_mount_field(mounts, DEFERRED_DATA_MOUNT, 2).unwrap_or("unmounted");
            report.check_eq(
                Phase::Deferred,
                "storage",
                format!("{DEFERRED_DATA_MOUNT}.fstype"),
                DEFERRED_DATA_FSTYPE,
                fstype,
            );
        }
        Err(_) => report.record(
            Phase::Deferred,
            Status::Drift,
            "storage",
            "/proc/mounts",
            "readable",
            "UNREADABLE",
        ),
    }

    path_buf.clear();
    path_buf.push_str("/sys/block/");
    path_buf.push_str(DEFERRED_DATA_BLOCK_DEV);
    path_buf.push_str("/queue/logical_block_size");
    match read_into(Path::new(path_buf.as_str()), scratch) {
        Ok(actual) => report.check_eq(
            Phase::Deferred,
            "storage",
            format!("{DEFERRED_DATA_BLOCK_DEV}.logical_block_size"),
            DEFERRED_DATA_SECTOR_BYTES,
            actual,
        ),
        Err(_) => report.record(
            Phase::Deferred,
            Status::Drift,
            "storage",
            format!("{DEFERRED_DATA_BLOCK_DEV}.logical_block_size"),
            DEFERRED_DATA_SECTOR_BYTES,
            "UNREADABLE",
        ),
    }

    match read_into(Path::new("/etc/os-release"), scratch) {
        Ok(os_rel) => {
            let ver = parse_os_release_version_id(os_rel).unwrap_or("unknown");
            report.check_eq(Phase::Deferred, "os", "fedora.version", DEFERRED_FEDORA_VERSION, ver);
        }
        Err(_) => report.record(
            Phase::Deferred,
            Status::Drift,
            "os",
            "fedora.version",
            DEFERRED_FEDORA_VERSION,
            "UNREADABLE",
        ),
    }

    match read_into(Path::new("/proc/sys/kernel/osrelease"), scratch) {
        Ok(kver) => {
            let ok = kernel_version_at_least(kver, DEFERRED_MIN_KERNEL);
            report.record(
                Phase::Deferred,
                if ok { Status::Pass } else { Status::Drift },
                "os",
                "kernel.release",
                format!(">={DEFERRED_MIN_KERNEL}"),
                kver,
            );
        }
        Err(_) => report.record(
            Phase::Deferred,
            Status::Drift,
            "os",
            "kernel.release",
            format!(">={DEFERRED_MIN_KERNEL}"),
            "UNREADABLE",
        ),
    }
}
