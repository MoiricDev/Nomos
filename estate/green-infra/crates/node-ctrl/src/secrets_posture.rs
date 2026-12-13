use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::OnceLock;

pub const DEFAULT_SEALED_CREDS_DIR: &str = "/etc/green-infra/sealed";

static TPM2_CACHED: OnceLock<bool> = OnceLock::new();

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SecretsPosture {
    pub tpm2_available: bool,
    pub sealed_creds: Vec<String>,
    pub runtime_creds: Vec<String>,
}

/// Probes local vTPM 2.0 availability (cached once) and lists credential basenames ONLY.
/// Never reads file contents.
pub fn probe_local_posture(runtime_creds_dir: Option<&Path>, sealed_dir: &Path) -> SecretsPosture {
    let tpm2_available = *TPM2_CACHED.get_or_init(detect_tpm2);
    let sealed_creds = list_dir_basenames(sealed_dir, Some(".cred"));
    let runtime_creds = runtime_creds_dir
        .map(|d| list_dir_basenames(d, None))
        .unwrap_or_default();
    SecretsPosture {
        tpm2_available,
        sealed_creds,
        runtime_creds,
    }
}

fn detect_tpm2() -> bool {
    Command::new("systemd-creds")
        .arg("has-tpm2")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
        && has_tss2_userspace()
}

fn has_tss2_userspace() -> bool {
    const LIB_DIRS: [&str; 5] = [
        "/usr/lib/x86_64-linux-gnu",
        "/usr/lib/aarch64-linux-gnu",
        "/usr/lib64",
        "/lib/x86_64-linux-gnu",
        "/lib64",
    ];
    LIB_DIRS
        .iter()
        .any(|dir| has_tss2_libs_in_dir(Path::new(dir)))
}

pub(crate) fn has_tss2_libs_in_dir(dir: &Path) -> bool {
    dir.join("libtss2-esys.so.0").exists() && dir.join("libtss2-tcti-device.so.0").exists()
}

pub(crate) fn list_dir_basenames(dir: &Path, required_suffix: Option<&str>) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if !ft.is_file() && !ft.is_symlink() {
            continue;
        }
        let Some(name) = entry.file_name().into_string().ok() else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        if let Some(sfx) = required_suffix
            && !name.ends_with(sfx)
        {
            continue;
        }
        out.push(name);
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_only_matching_basenames_without_reading_file_bytes() {
        let base = std::env::temp_dir().join(format!(
            "green-infra-secrets-posture-test-{}",
            std::process::id()
        ));
        let sealed = base.join("sealed");
        let runtime = base.join("runtime");
        let _ = std::fs::create_dir_all(&sealed);
        let _ = std::fs::create_dir_all(&runtime);
        std::fs::write(sealed.join("llm-api-key.cred"), b"ciphertext").unwrap();
        std::fs::write(sealed.join("note.txt"), b"ignore").unwrap();
        std::fs::write(sealed.join(".tmp.hidden.cred"), b"ignore").unwrap();
        std::fs::write(runtime.join("llm-api-key"), b"secret").unwrap();

        let p = probe_local_posture(Some(&runtime), &sealed);
        assert_eq!(p.sealed_creds, vec!["llm-api-key.cred".to_owned()]);
        assert_eq!(p.runtime_creds, vec!["llm-api-key".to_owned()]);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn requires_both_tss2_esys_and_tcti_device_libs() {
        let dir =
            std::env::temp_dir().join(format!("green-infra-tss2-dir-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!has_tss2_libs_in_dir(&dir));
        std::fs::write(dir.join("libtss2-esys.so.0"), b"").unwrap();
        assert!(!has_tss2_libs_in_dir(&dir));
        std::fs::write(dir.join("libtss2-tcti-device.so.0"), b"").unwrap();
        assert!(has_tss2_libs_in_dir(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
