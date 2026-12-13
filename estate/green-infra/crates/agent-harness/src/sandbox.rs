//! Zero-bubblewrap sandbox execution backed by upstream `metron-sandbox`
//! (Lane B Landlock ABI v3..v6 + seccomp-bpf + sealed `memfd` + systemd cgroup v2,
//! plus Lane A Wasmtime 51 AOT re-exports).

use metron_sandbox::{
    CgroupLimits, ExecSource, NamespacePolicy, NativeJailConfig,
    SandboxError as MetronSandboxError, require_disk_backed, run_direct_jail, run_native_jail,
    systemd_user_available,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use thiserror::Error;

pub use metron_sandbox::{
    LandlockPolicy, LaneALimits, LaneARequest, PINNED_WASMTIME_VERSION, SeccompPolicy,
    TrampolineSpec, run_lane_a_jail,
};

static UNIT_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Error)]
pub enum SandboxError {
    #[error("sandbox command must not be empty")]
    EmptyCommand,

    #[error("metron-sandbox error: {0}")]
    Metron(#[from] MetronSandboxError),

    #[error("sandbox execution I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxOutput {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
}

fn ensure_disk_backed_scratch(work_dir: &Path) -> Result<(PathBuf, bool), SandboxError> {
    let seq = UNIT_SEQ.fetch_add(1, Ordering::Relaxed);
    let candidate = work_dir.join(format!(".metron-scratch-{}-{seq}", std::process::id()));
    std::fs::create_dir_all(&candidate)?;
    if require_disk_backed(&candidate).is_ok() {
        return Ok((candidate, true));
    }
    let _ = std::fs::remove_dir_all(&candidate);

    let fallback_root = std::env::var_os("TMPDIR")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(|h| PathBuf::from(h).join(".cache/green-infra/sandbox-scratch"))
        })
        .unwrap_or_else(|| PathBuf::from("/var/tmp"));
    let fallback = fallback_root.join(format!("green-infra-scratch-{}-{seq}", std::process::id()));
    std::fs::create_dir_all(&fallback)?;
    Ok((fallback, true))
}

fn resolve_metron_jail(explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = explicit {
        return Some(p.to_path_buf());
    }
    for var in ["METRON_JAIL_BIN", "CARGO_BIN_EXE_metron-jail"] {
        if let Ok(v) = std::env::var(var)
            && !v.is_empty()
            && Path::new(&v).is_file()
        {
            return Some(PathBuf::from(v));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors().skip(1).take(6) {
            let candidate = ancestor.join("metron-jail");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let local = PathBuf::from(home).join(".local/bin/metron-jail");
        if local.is_file() {
            return Some(local);
        }
    }
    None
}

/// Builds a pure Lane B `NativeJailConfig` (Landlock + seccomp + sealed `memfd` + env clear).
pub fn build_native_jail_config(
    work_dir: &Path,
    scratch: PathBuf,
    argv: &[String],
    trampoline_bin: Option<PathBuf>,
) -> Result<NativeJailConfig, SandboxError> {
    let (program, args) = argv.split_first().ok_or(SandboxError::EmptyCommand)?;
    let resolved_program =
        std::fs::canonicalize(program).unwrap_or_else(|_| PathBuf::from(program));
    let resolved_trampoline = resolve_metron_jail(trampoline_bin.as_deref());
    let seq = UNIT_SEQ.fetch_add(1, Ordering::Relaxed);
    let cgroup = CgroupLimits {
        unit_name: format!("green-infra-agent-{}-{seq}", std::process::id()),
        scratch_reserve_bytes: 64 * 1024 * 1024,
        ..CgroupLimits::default()
    };
    Ok(NativeJailConfig {
        cgroup,
        primary: ExecSource::Path {
            path: resolved_program,
            sha256: None,
            label: "agent-tool".to_owned(),
        },
        inherited: Vec::new(),
        args: args.to_vec(),
        workspace: Some(work_dir.to_path_buf()),
        writable_workspace: true,
        scratch,
        ro_inputs: Vec::new(),
        workdir: work_dir.to_path_buf(),
        env: Vec::new(),
        trampoline_bin: resolved_trampoline,
        namespace_policy: NamespacePolicy::default(),
        allow_unix_sockets: false,
    })
}

/// Runs a command inside upstream `metron-sandbox` Lane B (Landlock + seccomp + `memfd` jail)
/// with zero network access, zero bubblewrap, and zero host env secrets.
pub async fn run_in_sandbox(
    work_dir: &Path,
    argv: &[String],
    trampoline_bin: Option<&Path>,
) -> Result<SandboxOutput, SandboxError> {
    if argv.is_empty() {
        return Err(SandboxError::EmptyCommand);
    }
    tokio::fs::create_dir_all(work_dir).await?;
    let work_dir = work_dir.to_path_buf();
    let argv = argv.to_vec();
    let trampoline = trampoline_bin.map(Path::to_path_buf);

    tokio::task::spawn_blocking(move || -> Result<SandboxOutput, SandboxError> {
        let (scratch, cleanup_scratch) = ensure_disk_backed_scratch(&work_dir)?;
        let cfg = build_native_jail_config(&work_dir, scratch.clone(), &argv, trampoline)?;
        let result = if systemd_user_available() {
            run_native_jail(&cfg, None).or_else(|_| run_direct_jail(&cfg, None))
        } else {
            run_direct_jail(&cfg, None)
        };
        if cleanup_scratch {
            let _ = std::fs::remove_dir_all(&scratch);
        }
        let completed = result?;
        Ok(SandboxOutput {
            exit_code: completed.exit_code.unwrap_or(-1),
            stdout: String::from_utf8_lossy(&completed.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&completed.stderr).into_owned(),
        })
    })
    .await
    .map_err(|e| SandboxError::Io(std::io::Error::other(e.to_string())))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use metron_sandbox::build_lane_b_spec;

    #[test]
    fn metron_lane_b_spec_enforces_landlock_tcp_deny_and_sanitized_env() {
        let cfg = build_native_jail_config(
            Path::new("/data/tmp/ws"),
            PathBuf::from("/data/tmp/scratch"),
            &["/bin/true".into()],
            None,
        )
        .unwrap();
        let spec = build_lane_b_spec(&cfg);
        assert!(spec.landlock.deny_tcp);
        assert!(spec.landlock.isolate_scope);
        assert!(!spec.env.iter().any(|(k, _)| k == "CREDENTIALS_DIRECTORY"));
        assert_eq!(PINNED_WASMTIME_VERSION, "51.0.0");
    }
}
