//! Pure, allocation-minimal parsers for procfs/sysfs/systemd/fstab/os-release + unit tests.

use std::fmt::Write;

/// Collapses ASCII whitespace runs (spaces/tabs/newlines) into single spaces.
pub fn normalize_ws(input: &str, out: &mut String) {
    out.clear();
    let mut first = true;
    for tok in input.split_ascii_whitespace() {
        if !first {
            out.push(' ');
        }
        out.push_str(tok);
        first = false;
    }
}

/// Extracts `[active]` token from kernel enum files (e.g. `always [advise] never`).
pub fn extract_bracketed(s: &str) -> Option<&str> {
    let start = s.find('[')? + 1;
    let end = s[start..].find(']')? + start;
    Some(&s[start..end])
}

/// Exact match for `nvme<digits>n<digits>` or `dm-<digits>` (excludes `nvme0c0n1` multipath).
pub fn is_managed_block_dev(name: &str) -> bool {
    if let Some(rest) = name.strip_prefix("dm-") {
        return !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit());
    }
    if let Some(rest) = name.strip_prefix("nvme") {
        let Some((ctrl, ns)) = rest.split_once('n') else {
            return false;
        };
        return !ctrl.is_empty()
            && !ns.is_empty()
            && ctrl.bytes().all(|b| b.is_ascii_digit())
            && ns.bytes().all(|b| b.is_ascii_digit());
    }
    false
}

/// Parses `systemctl show -p Id -p LoadState -p UnitFileState` stanzas separated by blank lines.
pub fn parse_systemd_show_stanzas(stdout: &str) -> Vec<(&str, &str, &str)> {
    let mut res = Vec::new();
    for block in stdout.split("\n\n") {
        let mut id = "";
        let mut load = "";
        let mut file_state = "";
        for line in block.lines() {
            if let Some(v) = line.strip_prefix("Id=") {
                id = v.trim();
            } else if let Some(v) = line.strip_prefix("LoadState=") {
                load = v.trim();
            } else if let Some(v) = line.strip_prefix("UnitFileState=") {
                file_state = v.trim();
            }
        }
        if !id.is_empty() {
            res.push((id, load, file_state));
        }
    }
    res
}

/// Returns mount options column for `mount_point` in `/etc/fstab` or `/proc/mounts`.
pub fn parse_mount_field<'a>(content: &'a str, mount_point: &str, col_idx: usize) -> Option<&'a str> {
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut cols = trimmed.split_ascii_whitespace();
        let _src = cols.next()?;
        if cols.next() == Some(mount_point) {
            return cols.nth(col_idx.saturating_sub(2));
        }
    }
    None
}

/// Parses `VERSION_ID=44` or `VERSION_ID="45"` from `/etc/os-release`.
pub fn parse_os_release_version_id(content: &str) -> Option<&str> {
    for line in content.lines() {
        if let Some(v) = line.strip_prefix("VERSION_ID=") {
            return Some(v.trim().trim_matches('"'));
        }
    }
    None
}

fn parse_semver_triplet(s: &str) -> Option<(u32, u32, u32)> {
    let core = s.split('-').next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

/// True if kernel release string `actual` (e.g. `7.4.1-200.fc45.x86_64`) >= `min` (`7.4.1`).
pub fn kernel_version_at_least(actual: &str, min: &str) -> bool {
    match (parse_semver_triplet(actual), parse_semver_triplet(min)) {
        (Some(a), Some(m)) => a >= m,
        _ => false,
    }
}

/// RFC 8259 JSON string escaping into a caller-owned buffer.
pub fn escape_json(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_proc_sys_tabs() {
        let mut buf = String::new();
        normalize_ws("4096\t131072\t16777216\n", &mut buf);
        assert_eq!(buf, "4096 131072 16777216");
    }

    #[test]
    fn filters_block_devices_strictly() {
        assert!(is_managed_block_dev("nvme0n1"));
        assert!(is_managed_block_dev("nvme12n3"));
        assert!(is_managed_block_dev("dm-0"));
        assert!(!is_managed_block_dev("nvme0c0n1"));
        assert!(!is_managed_block_dev("nvme0n1p1"));
        assert!(!is_managed_block_dev("sda"));
        assert!(!is_managed_block_dev("dm-"));
    }

    #[test]
    fn parses_systemd_show_with_not_found() {
        let sample = "Id=fstrim.timer\nLoadState=loaded\nUnitFileState=enabled\n\n\
                      Id=plocate-updatedb.timer\nLoadState=not-found\nUnitFileState=\n";
        let stanzas = parse_systemd_show_stanzas(sample);
        assert_eq!(stanzas.len(), 2);
        assert_eq!(stanzas[0], ("fstrim.timer", "loaded", "enabled"));
        assert_eq!(stanzas[1], ("plocate-updatedb.timer", "not-found", ""));
    }

    #[test]
    fn compares_kernel_versions() {
        assert!(kernel_version_at_least("7.4.1-200.fc45.x86_64", "7.4.1"));
        assert!(kernel_version_at_least("7.5.0", "7.4.1"));
        assert!(!kernel_version_at_least("7.3.4-200.fc44.x86_64", "7.4.1"));
        assert!(!kernel_version_at_least("7.4.0-rc5", "7.4.1"));
    }

    #[test]
    fn escapes_json_controls() {
        let mut out = String::new();
        escape_json("a\"b\\c\n\t\x01", &mut out);
        assert_eq!(out, "\"a\\\"b\\\\c\\n\\t\\u0001\"");
    }

    #[test]
    fn parses_fstab_and_os_release() {
        let fstab = "# comment\nUUID=1 /home btrfs subvol=home,noatime,zstd:1 0 0\n";
        assert_eq!(
            parse_mount_field(fstab, "/home", 3),
            Some("subvol=home,noatime,zstd:1")
        );
        assert_eq!(parse_mount_field(fstab, "/home", 2), Some("btrfs"));
        assert_eq!(
            parse_os_release_version_id("NAME=Fedora\nVERSION_ID=\"45\"\n"),
            Some("45")
        );
    }
}
