//! Pure offline vendored staging manifest, worker environment contract, and
//! deterministic Nix upload ordering.
//!
//! Enforces:
//! - Deterministic scratch archive path [`DEFAULT_SCRATCH_SRC_DIR`] (`/var/lib/nomos-scratch/src`).
//! - Vendored Cargo and Nix closure offline markers.
//! - Worker environment invariants (`CARGO_INCREMENTAL=0`, `SCCACHE_BASEDIRS`, `NO_PROXY`).
//! - Preemption flush cap of at most [`MAX_PREEMPTION_FLUSH_SECS`] (25 seconds).
//! - Strict Nix binary-cache upload ordering: [`NixUploadKind::NarZst`] ->
//!   [`NixUploadKind::NixCacheInfo`] -> [`NixUploadKind::NarInfo`].

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use crate::resource::Digest;

/// Canonical scratch directory where the vendored source archive is unpacked.
pub const DEFAULT_SCRATCH_SRC_DIR: &str = "/var/lib/nomos-scratch/src";

/// Required `CARGO_INCREMENTAL` setting for deterministic worker builds.
pub const REQUIRED_CARGO_INCREMENTAL: &str = "0";

/// Required `NO_PROXY` list so IMDS and internal IPv6 metadata bypass any proxy.
pub const REQUIRED_NO_PROXY: &str =
    "169.254.169.254,fd20:ce::254,metadata,metadata.google.internal";

/// Maximum preemption flush budget in seconds (`<= 25s`).
pub const MAX_PREEMPTION_FLUSH_SECS: u8 = 25;

/// Strict Nix cache upload phase order (`NarZst -> NixCacheInfo -> NarInfo`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NixUploadKind {
    /// Compressed NAR payload (`*.nar.zst`), uploaded first.
    NarZst = 0,
    /// Cache metadata (`nix-cache-info`), uploaded after NAR payloads.
    NixCacheInfo = 1,
    /// Store path metadata (`*.narinfo`), uploaded strictly last.
    NarInfo = 2,
}

impl NixUploadKind {
    /// Returns the monotonic phase rank (`0`, `1`, `2`).
    ///
    /// Complexity: $O(1)$ time and $O(1)$ auxiliary space.
    pub const fn rank(self) -> u8 {
        self as u8
    }

    /// Classifies a relative Nix cache object path by suffix/name.
    ///
    /// Complexity: $O(\lvert P \rvert)$ time in path length $\lvert P \rvert$; $O(1)$ auxiliary space.
    pub fn classify_object_name(name: &str) -> Option<Self> {
        if name.ends_with(".nar.zst") {
            Some(Self::NarZst)
        } else if name == "nix-cache-info" || name.ends_with("/nix-cache-info") {
            Some(Self::NixCacheInfo)
        } else if name.ends_with(".narinfo") {
            Some(Self::NarInfo)
        } else {
            None
        }
    }
}

/// Offline vendoring readiness marker for Cargo and Nix closures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VendoredClosureMarker {
    /// True when the Cargo vendor tree is bundled in the staging archive.
    pub cargo_vendored: bool,
    /// True when the Nix input closure is bundled in the staging archive.
    pub nix_closure_vendored: bool,
    /// Non-empty identifier of the sealed closure (for example a store hash or lock tag).
    pub closure_id: String,
}

impl VendoredClosureMarker {
    /// Validates that both Cargo and Nix closures are marked vendored and `closure_id` is non-empty.
    ///
    /// Complexity: $O(\lvert C \rvert)$ time in `closure_id` length $\lvert C \rvert$; $O(1)$ auxiliary space.
    pub fn validate(&self) -> Result<(), StagingError> {
        if !self.cargo_vendored {
            return Err(StagingError::MissingCargoVendorMarker);
        }
        if !self.nix_closure_vendored {
            return Err(StagingError::MissingNixClosureMarker);
        }
        if self.closure_id.trim().is_empty() {
            return Err(StagingError::EmptyClosureId);
        }
        Ok(())
    }
}

/// Pure staging manifest describing a deterministic offline source & closure bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagingManifest {
    /// BLAKE3 digest of the canonical staging archive.
    pub blake3_digest: Digest,
    /// Target scratch directory on the worker (must be [`DEFAULT_SCRATCH_SRC_DIR`]).
    pub archive_path: String,
    /// Offline vendored Cargo/Nix closure marker.
    pub vendored_closure: VendoredClosureMarker,
    /// Total uncompressed or archive payload size in bytes (must be non-zero).
    pub archive_bytes: u64,
}

impl StagingManifest {
    /// Validates the manifest against offline staging invariants.
    ///
    /// Complexity: $O(\lvert P \rvert + \lvert C \rvert)$ time in archive path length $\lvert P \rvert$
    /// and closure ID length $\lvert C \rvert$; $O(1)$ auxiliary space.
    pub fn validate(&self) -> Result<(), StagingError> {
        if self.archive_path != DEFAULT_SCRATCH_SRC_DIR {
            return Err(StagingError::InvalidArchivePath(self.archive_path.clone()));
        }
        if self.archive_bytes == 0 {
            return Err(StagingError::ZeroArchiveBytes);
        }
        if self.blake3_digest.as_bytes() == &[0u8; 32] {
            return Err(StagingError::ZeroDigest);
        }
        self.vendored_closure.validate()
    }
}

/// Deterministic worker environment and preemption specification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerEnvSpec {
    /// Value for `CARGO_INCREMENTAL` (must be `"0"`).
    pub cargo_incremental: String,
    /// Value for `SCCACHE_BASEDIRS` (must be [`DEFAULT_SCRATCH_SRC_DIR`]).
    pub sccache_basedirs: String,
    /// Value for `NO_PROXY` (must match [`REQUIRED_NO_PROXY`]).
    pub no_proxy: String,
    /// Preemption flush cap in seconds (`1..=25`).
    pub preemption_flush_secs: u8,
    /// Required upload phase order (must be `[NarZst, NixCacheInfo, NarInfo]`).
    pub upload_order: [NixUploadKind; 3],
}

impl Default for WorkerEnvSpec {
    fn default() -> Self {
        Self::canonical()
    }
}

impl WorkerEnvSpec {
    /// Returns the canonical worker environment specification.
    ///
    /// Complexity: $O(1)$ time and $O(1)$ auxiliary space.
    pub fn canonical() -> Self {
        Self {
            cargo_incremental: REQUIRED_CARGO_INCREMENTAL.to_string(),
            sccache_basedirs: DEFAULT_SCRATCH_SRC_DIR.to_string(),
            no_proxy: REQUIRED_NO_PROXY.to_string(),
            preemption_flush_secs: MAX_PREEMPTION_FLUSH_SECS,
            upload_order: [
                NixUploadKind::NarZst,
                NixUploadKind::NixCacheInfo,
                NixUploadKind::NarInfo,
            ],
        }
    }

    /// Validates all worker environment, preemption, and upload-ordering invariants.
    ///
    /// Complexity: $O(1)$ time (bounded constant string comparisons) and $O(1)$ auxiliary space.
    pub fn validate(&self) -> Result<(), StagingError> {
        if self.cargo_incremental != REQUIRED_CARGO_INCREMENTAL {
            return Err(StagingError::InvalidEnvVar {
                key: "CARGO_INCREMENTAL",
                actual: self.cargo_incremental.clone(),
            });
        }
        if self.sccache_basedirs != DEFAULT_SCRATCH_SRC_DIR {
            return Err(StagingError::InvalidEnvVar {
                key: "SCCACHE_BASEDIRS",
                actual: self.sccache_basedirs.clone(),
            });
        }
        if self.no_proxy != REQUIRED_NO_PROXY {
            return Err(StagingError::InvalidEnvVar {
                key: "NO_PROXY",
                actual: self.no_proxy.clone(),
            });
        }
        if self.preemption_flush_secs == 0 || self.preemption_flush_secs > MAX_PREEMPTION_FLUSH_SECS
        {
            return Err(StagingError::InvalidPreemptionFlushSecs(
                self.preemption_flush_secs,
            ));
        }
        if self.upload_order
            != [
                NixUploadKind::NarZst,
                NixUploadKind::NixCacheInfo,
                NixUploadKind::NarInfo,
            ]
        {
            return Err(StagingError::InvalidUploadOrder);
        }
        Ok(())
    }

    /// Returns the validated environment `(key, value)` pairs in deterministic order.
    ///
    /// Complexity: $O(1)$ time and $O(1)$ auxiliary space.
    pub fn env_pairs(&self) -> Result<[(&'static str, &str); 3], StagingError> {
        self.validate()?;
        Ok([
            ("CARGO_INCREMENTAL", self.cargo_incremental.as_str()),
            ("SCCACHE_BASEDIRS", self.sccache_basedirs.as_str()),
            ("NO_PROXY", self.no_proxy.as_str()),
        ])
    }
}

/// Validates that a sequence of upload kinds is monotonically non-decreasing in
/// [`NixUploadKind`] phase order (`NarZst -> NixCacheInfo -> NarInfo`).
///
/// Complexity: $O(\lvert U \rvert)$ time in the slice length $\lvert U \rvert$; $O(1)$ auxiliary space.
pub fn validate_upload_sequence(kinds: &[NixUploadKind]) -> Result<(), StagingError> {
    let mut max_rank = 0u8;
    for kind in kinds {
        let rank = kind.rank();
        if rank < max_rank {
            return Err(StagingError::InvalidUploadOrder);
        }
        max_rank = rank;
    }
    Ok(())
}

/// Returns indices into `kinds` sorted stably into canonical `NarZst -> NixCacheInfo -> NarInfo` order.
///
/// Complexity: $O(\lvert U \rvert)$ time and $O(\lvert U \rvert)$ auxiliary space via 3-bucket counting.
pub fn canonical_upload_indices(kinds: &[NixUploadKind]) -> Vec<usize> {
    let mut nar_zst = Vec::new();
    let mut cache_info = Vec::new();
    let mut nar_info = Vec::new();
    for (idx, kind) in kinds.iter().enumerate() {
        match kind {
            NixUploadKind::NarZst => nar_zst.push(idx),
            NixUploadKind::NixCacheInfo => cache_info.push(idx),
            NixUploadKind::NarInfo => nar_info.push(idx),
        }
    }
    let mut out = Vec::with_capacity(kinds.len());
    out.extend_from_slice(&nar_zst);
    out.extend_from_slice(&cache_info);
    out.extend_from_slice(&nar_info);
    out
}

/// Errors returned when validating offline staging manifests or worker environment specs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StagingError {
    /// Archive path does not match [`DEFAULT_SCRATCH_SRC_DIR`].
    InvalidArchivePath(String),
    /// Archive byte size must be non-zero.
    ZeroArchiveBytes,
    /// BLAKE3 digest cannot be all zeros.
    ZeroDigest,
    /// Cargo vendored closure marker is false.
    MissingCargoVendorMarker,
    /// Nix closure vendored marker is false.
    MissingNixClosureMarker,
    /// Closure identifier is empty or whitespace.
    EmptyClosureId,
    /// A required worker environment variable does not match policy.
    InvalidEnvVar {
        /// Environment variable name.
        key: &'static str,
        /// Observed non-conforming value.
        actual: String,
    },
    /// Preemption flush cap is `0` or exceeds [`MAX_PREEMPTION_FLUSH_SECS`].
    InvalidPreemptionFlushSecs(u8),
    /// Upload order violates `NarZst -> NixCacheInfo -> NarInfo`.
    InvalidUploadOrder,
}

impl fmt::Display for StagingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidArchivePath(path) => write!(
                f,
                "invalid staging archive path `{path}` (expected `{DEFAULT_SCRATCH_SRC_DIR}`)"
            ),
            Self::ZeroArchiveBytes => write!(f, "staging archive_bytes must be non-zero"),
            Self::ZeroDigest => write!(f, "staging blake3_digest must be non-zero"),
            Self::MissingCargoVendorMarker => {
                write!(f, "staging manifest missing cargo_vendored marker")
            }
            Self::MissingNixClosureMarker => {
                write!(f, "staging manifest missing nix_closure_vendored marker")
            }
            Self::EmptyClosureId => write!(f, "staging closure_id must not be empty"),
            Self::InvalidEnvVar { key, actual } => {
                write!(f, "invalid worker env `{key}` = `{actual}`")
            }
            Self::InvalidPreemptionFlushSecs(secs) => write!(
                f,
                "invalid preemption flush budget {secs}s (must be 1..={MAX_PREEMPTION_FLUSH_SECS}s)"
            ),
            Self::InvalidUploadOrder => write!(
                f,
                "upload order violates strict NarZst -> NixCacheInfo -> NarInfo sequence"
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_manifest() -> StagingManifest {
        StagingManifest {
            blake3_digest: Digest::from_bytes([0x42; 32]),
            archive_path: DEFAULT_SCRATCH_SRC_DIR.to_string(),
            vendored_closure: VendoredClosureMarker {
                cargo_vendored: true,
                nix_closure_vendored: true,
                closure_id: "closure-s11-01".to_string(),
            },
            archive_bytes: 1024 * 1024,
        }
    }

    #[test]
    fn valid_manifest_and_canonical_env_pass() {
        assert!(valid_manifest().validate().is_ok());
        let env = WorkerEnvSpec::canonical();
        assert!(env.validate().is_ok());
        assert_eq!(
            env.env_pairs().unwrap(),
            [
                ("CARGO_INCREMENTAL", "0"),
                ("SCCACHE_BASEDIRS", "/var/lib/nomos-scratch/src"),
                (
                    "NO_PROXY",
                    "169.254.169.254,fd20:ce::254,metadata,metadata.google.internal"
                ),
            ]
        );
    }

    #[test]
    fn rejects_non_canonical_archive_path_and_unvendored_markers() {
        let mut m = valid_manifest();
        m.archive_path = "/tmp/src".to_string();
        assert!(matches!(
            m.validate(),
            Err(StagingError::InvalidArchivePath(_))
        ));

        let mut m2 = valid_manifest();
        m2.vendored_closure.cargo_vendored = false;
        assert_eq!(m2.validate(), Err(StagingError::MissingCargoVendorMarker));

        let mut m3 = valid_manifest();
        m3.vendored_closure.nix_closure_vendored = false;
        assert_eq!(m3.validate(), Err(StagingError::MissingNixClosureMarker));
    }

    #[test]
    fn rejects_preemption_over_25s_and_bad_env() {
        let mut env = WorkerEnvSpec::canonical();
        env.preemption_flush_secs = 26;
        assert_eq!(
            env.validate(),
            Err(StagingError::InvalidPreemptionFlushSecs(26))
        );

        let mut env2 = WorkerEnvSpec::canonical();
        env2.cargo_incremental = "1".to_string();
        assert!(matches!(
            env2.validate(),
            Err(StagingError::InvalidEnvVar {
                key: "CARGO_INCREMENTAL",
                ..
            })
        ));
    }

    #[test]
    fn enforces_strict_nar_zst_before_narinfo_order() {
        assert!(
            validate_upload_sequence(&[
                NixUploadKind::NarZst,
                NixUploadKind::NarZst,
                NixUploadKind::NixCacheInfo,
                NixUploadKind::NarInfo,
            ])
            .is_ok()
        );

        assert_eq!(
            validate_upload_sequence(&[NixUploadKind::NarInfo, NixUploadKind::NarZst]),
            Err(StagingError::InvalidUploadOrder)
        );

        let sorted = canonical_upload_indices(&[
            NixUploadKind::NarInfo,
            NixUploadKind::NarZst,
            NixUploadKind::NixCacheInfo,
            NixUploadKind::NarZst,
        ]);
        assert_eq!(sorted, alloc::vec![1, 3, 2, 0]);
    }
}
