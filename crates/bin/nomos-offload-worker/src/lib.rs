//! Nomos Spot offload worker library.
//!
//! Enforces:
//! - [`TmpfsKeyGuard`]: writes Secret Manager Nix signing key to a `0400` file
//!   under `/run/offload-secrets/` (configurable for tests), zeroizes its buffer,
//!   and unlinks the file on `Drop` without ever logging plaintext.
//! - Atomic Nix binary-cache upload ordering (`NarZst -> NixCacheInfo -> NarInfo`)
//!   via [`nomos_app::offload::execute_ordered_nix_uploads`].
//! - `<= 25s` SIGTERM preemption flush budget.

#![forbid(unsafe_code)]

pub mod nar;
pub mod sign;

use std::fmt;
use std::fs::{self, OpenOptions, Permissions};
use std::future::Future;
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use nomos_app::offload::{NixUploadArtifact, StagingPlanError, execute_ordered_nix_uploads};
use nomos_cloud::{ObjectMeta, ObjectStore};
use nomos_core::cipher::Secret;
use nomos_core::offload::staging::{MAX_PREEMPTION_FLUSH_SECS, StagingManifest, WorkerEnvSpec};
use zeroize::Zeroize;

/// Default tmpfs directory for ephemeral Nix signing keys on Spot workers.
pub const DEFAULT_SECRET_TMPFS_DIR: &str = "/run/offload-secrets";

/// Errors returned by [`TmpfsKeyGuard`] or worker preemption flush operations.
#[derive(Debug)]
pub enum WorkerError {
    /// Secret key payload was empty.
    EmptySigningKey,
    /// Secret filename was invalid (must be a single relative filename).
    InvalidSecretFileName(String),
    /// Filesystem I/O error while materializing or protecting the tmpfs key file.
    Io(std::io::Error),
    /// Staging validation or ordered upload error.
    Staging(StagingPlanError),
    /// Preemption flush exceeded the `<= 25s` budget.
    PreemptionFlushTimedOut {
        /// Configured budget in seconds.
        budget_secs: u8,
    },
}

impl fmt::Display for WorkerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptySigningKey => write!(f, "nix signing key must not be empty"),
            Self::InvalidSecretFileName(name) => {
                write!(f, "invalid tmpfs secret filename `{name}`")
            }
            Self::Io(err) => write!(f, "worker tmpfs I/O error: {err}"),
            Self::Staging(err) => write!(f, "{err}"),
            Self::PreemptionFlushTimedOut { budget_secs } => {
                write!(f, "preemption flush exceeded {budget_secs}s budget")
            }
        }
    }
}

impl std::error::Error for WorkerError {}

impl From<std::io::Error> for WorkerError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<StagingPlanError> for WorkerError {
    fn from(err: StagingPlanError) -> Self {
        Self::Staging(err)
    }
}

/// RAII guard for a Nix signing key materialized in tmpfs with `0400` permissions.
///
/// Zeroizes the in-memory key buffer and unlinks the tmpfs file on [`Drop`].
/// Never logs or formats the secret key bytes (invariant N8).
pub struct TmpfsKeyGuard {
    path: PathBuf,
    key_buf: Vec<u8>,
}

impl fmt::Debug for TmpfsKeyGuard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TmpfsKeyGuard")
            .field("path", &self.path)
            .field("key_buf", &"[redacted]")
            .finish()
    }
}

impl TmpfsKeyGuard {
    /// Materializes `signing_key` into `dir/file_name` with mode `0400`.
    ///
    /// Complexity: $O(\lvert K \rvert)$ time and $O(\lvert K \rvert)$ auxiliary space in key length $\lvert K \rvert$.
    pub fn write_to_dir(
        dir: &Path,
        file_name: &str,
        signing_key: &Secret<Vec<u8>>,
    ) -> Result<Self, WorkerError> {
        if file_name.is_empty()
            || file_name == "."
            || file_name == ".."
            || file_name.contains('/')
            || file_name.contains('\\')
        {
            return Err(WorkerError::InvalidSecretFileName(file_name.to_owned()));
        }
        let raw = signing_key.expose();
        if raw.is_empty() {
            return Err(WorkerError::EmptySigningKey);
        }

        fs::create_dir_all(dir)?;
        let path = dir.join(file_name);

        let mut file = OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .mode(0o600)
            .open(&path)?;
        file.write_all(raw)?;
        file.sync_all()?;
        drop(file);
        fs::set_permissions(&path, Permissions::from_mode(0o400))?;

        Ok(Self {
            path,
            key_buf: raw.clone(),
        })
    }

    /// Materializes `signing_key` under [`DEFAULT_SECRET_TMPFS_DIR`].
    ///
    /// Complexity: $O(\lvert K \rvert)$ time and $O(\lvert K \rvert)$ auxiliary space.
    pub fn write_default(
        file_name: &str,
        signing_key: &Secret<Vec<u8>>,
    ) -> Result<Self, WorkerError> {
        Self::write_to_dir(Path::new(DEFAULT_SECRET_TMPFS_DIR), file_name, signing_key)
    }

    /// Returns the filesystem path to the `0400` tmpfs key file.
    ///
    /// Complexity: $O(1)$ time and $O(1)$ auxiliary space.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TmpfsKeyGuard {
    fn drop(&mut self) {
        self.key_buf.zeroize();
        let _ = fs::remove_file(&self.path);
    }
}

/// Executes an async flush future bounded by `env_spec.preemption_flush_secs` (`<= 25s`).
///
/// Complexity: $O(1)$ wrapper overhead around `flush_fut`.
pub async fn run_preemption_flush<F, T>(
    env_spec: &WorkerEnvSpec,
    flush_fut: F,
) -> Result<T, WorkerError>
where
    F: Future<Output = Result<T, WorkerError>>,
{
    env_spec.validate().map_err(StagingPlanError::from)?;
    let budget_secs = env_spec
        .preemption_flush_secs
        .min(MAX_PREEMPTION_FLUSH_SECS);
    match tokio::time::timeout(Duration::from_secs(u64::from(budget_secs)), flush_fut).await {
        Ok(res) => res,
        Err(_) => Err(WorkerError::PreemptionFlushTimedOut { budget_secs }),
    }
}

/// Validates staging manifest + worker env, then flushes Nix cache artifacts in strict
/// `NarZst -> NixCacheInfo -> NarInfo` order within the `<= 25s` preemption budget.
///
/// Complexity: $O(\lvert A \rvert \cdot \lvert K \rvert)$ planning plus $\lvert A \rvert$ sequential
/// [`ObjectStore::put_object`] RPCs; $O(\lvert A \rvert)$ auxiliary space.
pub async fn flush_nix_artifacts_atomically<S: ObjectStore>(
    store: &S,
    bucket: &str,
    prefix: &str,
    manifest: &StagingManifest,
    env_spec: &WorkerEnvSpec,
    artifacts: &[NixUploadArtifact],
) -> Result<Vec<ObjectMeta>, WorkerError> {
    run_preemption_flush(env_spec, async move {
        execute_ordered_nix_uploads(store, bucket, prefix, manifest, env_spec, artifacts)
            .await
            .map_err(WorkerError::from)
    })
    .await
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::Mutex;

    use nomos_cloud::{CloudError, ObjectKey, PrefixSummary};
    use nomos_core::offload::staging::{
        DEFAULT_SCRATCH_SRC_DIR, NixUploadKind, VendoredClosureMarker,
    };
    use nomos_core::resource::Digest;

    use super::*;

    struct RecordingStore {
        order: Mutex<Vec<String>>,
    }

    impl ObjectStore for RecordingStore {
        fn put_object<'a>(
            &'a self,
            key: &'a ObjectKey,
            body: &'a [u8],
            content_type: &'a str,
        ) -> Pin<Box<dyn Future<Output = Result<ObjectMeta, CloudError>> + Send + 'a>> {
            Box::pin(async move {
                self.order.lock().unwrap().push(key.name.clone());
                Ok(ObjectMeta {
                    key: key.clone(),
                    size_bytes: body.len() as u64,
                    generation: Some("1".to_owned()),
                    content_type: Some(content_type.to_owned()),
                })
            })
        }

        fn get_object<'a>(
            &'a self,
            _key: &'a ObjectKey,
        ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, CloudError>> + Send + 'a>> {
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn list_prefix_bytes<'a>(
            &'a self,
            bucket: &'a str,
            prefix: &'a str,
            _page_token: Option<&'a str>,
        ) -> Pin<Box<dyn Future<Output = Result<PrefixSummary, CloudError>> + Send + 'a>> {
            Box::pin(async move {
                Ok(PrefixSummary {
                    bucket: bucket.to_owned(),
                    prefix: prefix.to_owned(),
                    object_count: 0,
                    total_bytes: 0,
                    next_page_token: None,
                })
            })
        }

        fn delete_object<'a>(
            &'a self,
            _key: &'a ObjectKey,
        ) -> Pin<Box<dyn Future<Output = Result<(), CloudError>> + Send + 'a>> {
            Box::pin(async move { Ok(()) })
        }
    }

    #[test]
    fn tmpfs_key_guard_sets_0400_and_unlinks_on_drop() {
        let tmp = std::env::temp_dir().join(format!("nomos-s11-key-test-{}", std::process::id()));
        let key_path = tmp.join("cache-key.sec");
        let secret = Secret::new(b"nomos-cache-1:deadbeef".to_vec());

        {
            let guard = TmpfsKeyGuard::write_to_dir(&tmp, "cache-key.sec", &secret).expect("guard");
            assert_eq!(guard.path(), key_path.as_path());
            let mode = fs::metadata(guard.path()).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o400);
            assert!(format!("{guard:?}").contains("[redacted]"));
        }

        assert!(!key_path.exists());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn atomic_flush_enforces_nar_zst_before_narinfo_and_preemption_budget() {
        let store = RecordingStore {
            order: Mutex::new(Vec::new()),
        };
        let manifest = StagingManifest {
            blake3_digest: Digest::from_bytes([0x22; 32]),
            archive_path: DEFAULT_SCRATCH_SRC_DIR.to_owned(),
            vendored_closure: VendoredClosureMarker {
                cargo_vendored: true,
                nix_closure_vendored: true,
                closure_id: "s11-worker-test".to_owned(),
            },
            archive_bytes: 2048,
        };
        let env_spec = WorkerEnvSpec::canonical();
        let artifacts = vec![
            NixUploadArtifact {
                kind: NixUploadKind::NarInfo,
                relative_key: "xyz.narinfo".to_owned(),
                content_type: "text/x-nix-narinfo".to_owned(),
                body: b"narinfo".to_vec(),
            },
            NixUploadArtifact {
                kind: NixUploadKind::NarZst,
                relative_key: "nar/xyz.nar.zst".to_owned(),
                content_type: "application/zstd".to_owned(),
                body: b"narzst".to_vec(),
            },
        ];

        let res = flush_nix_artifacts_atomically(
            &store,
            "sample-offload-cache",
            "nix",
            &manifest,
            &env_spec,
            &artifacts,
        )
        .await
        .expect("flush");
        assert_eq!(res.len(), 2);
        assert_eq!(
            *store.order.lock().unwrap(),
            vec!["nix/nar/xyz.nar.zst", "nix/xyz.narinfo"]
        );

        let mut tight_env = WorkerEnvSpec::canonical();
        tight_env.preemption_flush_secs = 1;
        let timed_out = run_preemption_flush(&tight_env, async {
            tokio::time::sleep(Duration::from_secs(2)).await;
            Ok(())
        })
        .await;
        assert!(matches!(
            timed_out,
            Err(WorkerError::PreemptionFlushTimedOut { budget_secs: 1 })
        ));
    }
}
