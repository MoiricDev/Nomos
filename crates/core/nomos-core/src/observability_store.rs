#![forbid(unsafe_code)]
//! Pure `#![no_std]` declarative Google Cloud iterable `FabricO11y` store planner
//! and fail-closed `CanonicalEvidenceBarrier` experiment checkability gate.

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::net::IpAddr;

use crate::assessment::{Assessment, Variance};
use crate::mesh::address::MESH_ULA_PREFIX;

/// Hard server concurrency ceiling for simultaneous `Spindle` sessions (`FabricO11y` limit).
pub const FABRICO11Y_MAX_CONCURRENT_CONNECTIONS: u16 = 32;

/// Maximum number of distinct `Spindle` origins enrolled on one `FabricO11y` store instance.
pub const FABRICO11Y_MAX_ENROLLED_ORIGINS: usize = 32;

/// Maximum ASCII byte length of an enrolled `Spindle` origin identifier.
pub const FABRICO11Y_MAX_ORIGIN_ID_LEN: usize = 64;

/// Canonical persistent mount root for iterable `FabricO11y` storage.
pub const FABRICO11Y_CANONICAL_BASE_DIR: &str = "/var/lib/fabrico11y";

/// Canonical append-only store subdirectory under [`FABRICO11Y_CANONICAL_BASE_DIR`].
pub const FABRICO11Y_CANONICAL_SUBDIR: &str = "/var/lib/fabrico11y/canonical";

/// Canonical projection store subdirectory under [`FABRICO11Y_CANONICAL_BASE_DIR`].
pub const FABRICO11Y_PROJECTION_SUBDIR: &str = "/var/lib/fabrico11y/projection";

/// Canonical self-telemetry store subdirectory under [`FABRICO11Y_CANONICAL_BASE_DIR`].
pub const FABRICO11Y_TELEMETRY_SUBDIR: &str = "/var/lib/fabrico11y/telemetry";

const FORBIDDEN_VOLATILE_PREFIXES: &[&str] =
    &["/tmp", "/var/tmp", "/dev/shm", "/run/shm", "/nix/store"];

/// Typed fail-closed rejection reason emitted by [`CanonicalEvidenceBarrier::verify`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvidenceBarrierRejectReason {
    /// Receiver `authority` UUID does not match the expected canonical store authority.
    AuthorityMismatch,
    /// Claiming `Spindle` origin is not enrolled on the canonical store.
    OriginUnenrolled,
    /// Claim receipt cites `required_record_id == 0` instead of a 1-indexed sequence ID.
    ZeroRequiredRecordId,
    /// One or more sequence gaps exist in the canonical custody range (`observed_gaps > 0`).
    ObservedGapsPresent,
    /// Query coverage was truncated before reaching the required custody horizon.
    TruncatedCoverage,
    /// Canonical store frontier has not yet durably ingested `required_record_id`.
    CanonicalBehindReceipt,
    /// Queryable projection frontier lags behind `canonical_frontier`.
    ProjectionBehindCanonical,
}

impl EvidenceBarrierRejectReason {
    /// Stable snake-case wire identifier (`O(1)`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AuthorityMismatch => "authority_mismatch",
            Self::OriginUnenrolled => "origin_unenrolled",
            Self::ZeroRequiredRecordId => "zero_required_record_id",
            Self::ObservedGapsPresent => "observed_gaps_present",
            Self::TruncatedCoverage => "truncated_coverage",
            Self::CanonicalBehindReceipt => "canonical_behind_receipt",
            Self::ProjectionBehindCanonical => "projection_behind_canonical",
        }
    }
}

impl fmt::Display for EvidenceBarrierRejectReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Canonical custody and projection frontier observation checked before certifying any
/// experiment claim or mechanism promotion/pruning verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EvidenceBarrierObservation {
    /// True iff the queried receiver `authority` UUID matches the expected canonical store.
    pub authority_match: bool,
    /// True iff the claiming `Spindle` origin is actively enrolled on the receiver.
    pub origin_enrolled: bool,
    /// Count of missing sequence IDs reported across the origin's custody stream.
    pub observed_gaps: u64,
    /// True iff the progress or projection query response was truncated.
    pub truncated: bool,
    /// Minimum 1-indexed `Spindle` record ID required to substantiate the claim receipt.
    pub required_record_id: u64,
    /// Highest contiguous record ID durably committed in `/var/lib/fabrico11y/canonical`.
    pub canonical_frontier: u64,
    /// Highest record ID materialized and ready in `/var/lib/fabrico11y/projection`.
    pub projection_frontier: u64,
}

/// Deterministic checkability verdict returned by [`CanonicalEvidenceBarrier::verify`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EvidenceBarrierVerdict {
    /// True iff all custody, gap, and `required <= canonical <= projection` invariants hold.
    pub checkable: bool,
    /// Canonical Nomos [`Assessment`] (`Satisfied` when checkable, `Variance(Broken)` otherwise).
    pub assessment: Assessment,
    /// Typed fail-closed rejection reason when `checkable == false`.
    pub reject_reason: Option<EvidenceBarrierRejectReason>,
    /// Echoed required receipt record ID.
    pub required_record_id: u64,
    /// Echoed canonical store frontier.
    pub canonical_frontier: u64,
    /// Echoed projection frontier.
    pub projection_frontier: u64,
}

const fn rejected_barrier_verdict(
    obs: &EvidenceBarrierObservation,
    reason: EvidenceBarrierRejectReason,
) -> EvidenceBarrierVerdict {
    EvidenceBarrierVerdict {
        checkable: false,
        assessment: Assessment::Variance(Variance::Broken),
        reject_reason: Some(reason),
        required_record_id: obs.required_record_id,
        canonical_frontier: obs.canonical_frontier,
        projection_frontier: obs.projection_frontier,
    }
}

/// Evaluates fail-closed canonical experiment evidence checkability (`O(1)` time, `O(1)` space).
#[must_use]
pub const fn verify_evidence_barrier(obs: &EvidenceBarrierObservation) -> EvidenceBarrierVerdict {
    if !obs.authority_match {
        return rejected_barrier_verdict(obs, EvidenceBarrierRejectReason::AuthorityMismatch);
    }
    if !obs.origin_enrolled {
        return rejected_barrier_verdict(obs, EvidenceBarrierRejectReason::OriginUnenrolled);
    }
    if obs.required_record_id == 0 {
        return rejected_barrier_verdict(obs, EvidenceBarrierRejectReason::ZeroRequiredRecordId);
    }
    if obs.observed_gaps > 0 {
        return rejected_barrier_verdict(obs, EvidenceBarrierRejectReason::ObservedGapsPresent);
    }
    if obs.truncated {
        return rejected_barrier_verdict(obs, EvidenceBarrierRejectReason::TruncatedCoverage);
    }
    if obs.canonical_frontier < obs.required_record_id {
        return rejected_barrier_verdict(obs, EvidenceBarrierRejectReason::CanonicalBehindReceipt);
    }
    if obs.projection_frontier < obs.canonical_frontier {
        return rejected_barrier_verdict(
            obs,
            EvidenceBarrierRejectReason::ProjectionBehindCanonical,
        );
    }
    EvidenceBarrierVerdict {
        checkable: true,
        assessment: Assessment::Satisfied,
        reject_reason: None,
        required_record_id: obs.required_record_id,
        canonical_frontier: obs.canonical_frontier,
        projection_frontier: obs.projection_frontier,
    }
}

/// Single-owner capability facade for `observability-evidence-barrier`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CanonicalEvidenceBarrier;

impl CanonicalEvidenceBarrier {
    /// Verifies canonical custody and projection readiness for an experiment claim (`O(1)`).
    #[must_use]
    pub const fn verify(obs: &EvidenceBarrierObservation) -> EvidenceBarrierVerdict {
        verify_evidence_barrier(obs)
    }
}

/// GCE Spot preemption action configured on the iterable `FabricO11y` VM.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpotTerminationAction {
    /// Preserve boot and attached non-auto-delete persistent disks across preemption (`STOP`).
    Stop,
    /// Destructive preemption (`DELETE`), forbidden for canonical observability stores.
    Delete,
}

impl SpotTerminationAction {
    /// Canonical GCE wire token (`"STOP"` or `"DELETE"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Stop => "STOP",
            Self::Delete => "DELETE",
        }
    }
}

impl fmt::Display for SpotTerminationAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Enrolled `Spindle` origin identity and out-of-store `0600` credential file path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpindleOriginSpec {
    /// Unique `Spindle` origin identifier (`[a-zA-Z0-9_-]{1,64}`).
    pub origin_id: String,
    /// Canonical absolute path to the origin's `0600` credential file (never inline secret material).
    pub credential_file: String,
}

/// Desired declarative profile for a `Nomos`-managed iterable Google Cloud `FabricO11y` store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservabilityStoreProfile {
    /// Canonical persistent mount point (`/var/lib/fabrico11y` or child).
    pub data_root: String,
    /// Canonical absolute path to the `0600` reader credential file.
    pub reader_credential_file: String,
    /// True iff `data_root` is backed by a detached persistent disk.
    pub detached_persistent_disk: bool,
    /// True iff `data_root` is mounted on `tmpfs` / `ramfs` (must be `false`).
    pub mount_is_tmpfs: bool,
    /// Canonical append-only storage quota in bytes (`> 0`).
    pub quota_bytes: u64,
    /// Materialized projection storage quota in bytes (`> 0`).
    pub projection_quota_bytes: u64,
    /// Listener IP address (loopback or `fd4e:6f6d:6f73::/48` WireGuard ULA).
    pub listen_addr: IpAddr,
    /// Listener TCP port (`1..=65535`).
    pub listen_port: u16,
    /// Concurrent `Spindle` session cap (`1..=32`).
    pub max_connections: u16,
    /// GCE Spot preemption action (`SpotTerminationAction::Stop` required).
    pub termination_action: SpotTerminationAction,
    /// GCE `autoDelete` flag on the canonical persistent disk (`false` required).
    pub auto_delete_data_disk: bool,
    /// Enrolled `Spindle` origins (`1..=32`, distinct IDs and distinct credential paths).
    pub origins: Vec<SpindleOriginSpec>,
}

/// Validated, deterministic `FabricO11y` store and `Spindle` multi-origin enrollment plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpindleEnrollmentPlan {
    /// Validated canonical append-only directory (`<data_root>/canonical`).
    pub canonical_dir: String,
    /// Validated materialized projection directory (`<data_root>/projection`).
    pub projection_dir: String,
    /// Validated self-telemetry directory (`<data_root>/telemetry`).
    pub telemetry_dir: String,
    /// Validated `0600` reader credential file path.
    pub reader_credential_file: String,
    /// Formatted TCP socket endpoint (`127.0.0.1:17440` or `[fd4e:6f6d:6f73::11]:17440`).
    pub listen_endpoint: String,
    /// Admitted concurrent `Spindle` session ceiling (`1..=32`).
    pub max_connections: u16,
    /// Admitted canonical store byte quota.
    pub quota_bytes: u64,
    /// Admitted projection store byte quota.
    pub projection_quota_bytes: u64,
    /// Verified Spot preemption preservation policy (`SpotTerminationAction::Stop`).
    pub termination_action: SpotTerminationAction,
    /// Verified persistent data disk preservation flag (`false`).
    pub auto_delete_data_disk: bool,
    /// Canonically `origin_id`-sorted `Spindle` origin enrollments.
    pub enrolled_origins: Vec<SpindleOriginSpec>,
}

/// Typed fail-closed validation error returned by [`plan_observability_store`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObservabilityStoreRejectReason {
    /// `data_root` is empty, relative, root `/`, contains `.`/`..`/`//`/trailing `/`, or illegal chars.
    InvalidDataRootPath,
    /// `data_root` resides under `/tmp`, `/var/tmp`, `/dev/shm`, `/run/shm`, or `/nix/store`.
    VolatileDataRoot,
    /// `data_root` is outside `/var/lib/fabrico11y`.
    NonCanonicalDataRoot,
    /// `data_root` uses a volatile `tmpfs` mount.
    TmpfsMountForbidden,
    /// `data_root` is not backed by a detached persistent disk.
    DetachedPersistentDiskRequired,
    /// `quota_bytes == 0`.
    ZeroCanonicalQuota,
    /// `projection_quota_bytes == 0`.
    ZeroProjectionQuota,
    /// `listen_port == 0`.
    ZeroListenPort,
    /// `listen_addr` is wildcard (`0.0.0.0` / `[::]`), public, or outside loopback and `fd4e:6f6d:6f73::/48`.
    UnapprovedListenAddress,
    /// `max_connections == 0`.
    ZeroMaxConnections,
    /// `max_connections > 32`.
    MaxConnectionsExceedsCap,
    /// `termination_action != SpotTerminationAction::Stop`.
    NonStopTerminationAction,
    /// `auto_delete_data_disk == true`.
    AutoDeleteDataDiskForbidden,
    /// Zero `Spindle` origins enrolled.
    EmptyOriginSet,
    /// More than `32` `Spindle` origins enrolled.
    TooManyOrigins,
    /// Origin identifier is empty, exceeds `64` bytes, or contains characters outside `[a-zA-Z0-9_-]`.
    InvalidOriginId,
    /// Reader credential file path is relative, unclean, or carries inline secret characters.
    InvalidReaderCredentialPath,
    /// Reader credential file path resides under `/tmp`, `/var/tmp`, `/dev/shm`, `/run/shm`, or `/nix/store`.
    VolatileReaderCredentialPath,
    /// Credential file path is relative, unclean, or carries inline secret characters.
    InvalidCredentialPath,
    /// Credential file path resides under `/tmp`, `/var/tmp`, `/dev/shm`, `/run/shm`, or `/nix/store`.
    VolatileCredentialPath,
    /// Two or more origins share the same `origin_id`.
    DuplicateOriginId,
    /// Two or more origins share the same `credential_file`.
    DuplicateCredentialPath,
}

impl ObservabilityStoreRejectReason {
    /// Stable snake-case wire identifier (`O(1)`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidDataRootPath => "invalid_data_root_path",
            Self::VolatileDataRoot => "volatile_data_root",
            Self::NonCanonicalDataRoot => "non_canonical_data_root",
            Self::TmpfsMountForbidden => "tmpfs_mount_forbidden",
            Self::DetachedPersistentDiskRequired => "detached_persistent_disk_required",
            Self::ZeroCanonicalQuota => "zero_canonical_quota",
            Self::ZeroProjectionQuota => "zero_projection_quota",
            Self::ZeroListenPort => "zero_listen_port",
            Self::UnapprovedListenAddress => "unapproved_listen_address",
            Self::ZeroMaxConnections => "zero_max_connections",
            Self::MaxConnectionsExceedsCap => "max_connections_exceeds_cap",
            Self::NonStopTerminationAction => "non_stop_termination_action",
            Self::AutoDeleteDataDiskForbidden => "auto_delete_data_disk_forbidden",
            Self::EmptyOriginSet => "empty_origin_set",
            Self::TooManyOrigins => "too_many_origins",
            Self::InvalidOriginId => "invalid_origin_id",
            Self::InvalidReaderCredentialPath => "invalid_reader_credential_path",
            Self::VolatileReaderCredentialPath => "volatile_reader_credential_path",
            Self::InvalidCredentialPath => "invalid_credential_path",
            Self::VolatileCredentialPath => "volatile_credential_path",
            Self::DuplicateOriginId => "duplicate_origin_id",
            Self::DuplicateCredentialPath => "duplicate_credential_path",
        }
    }
}

impl fmt::Display for ObservabilityStoreRejectReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

fn is_clean_path_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'.' | b'-')
}

fn is_clean_absolute_path(path: &str) -> bool {
    let Some(rest) = path.strip_prefix('/') else {
        return false;
    };
    !rest.is_empty()
        && path.bytes().all(is_clean_path_char)
        && !rest
            .split('/')
            .any(|seg| seg.is_empty() || seg == "." || seg == "..")
}

fn is_under_or_equal(path: &str, dir: &str) -> bool {
    match path.strip_prefix(dir) {
        Some(rest) => rest.is_empty() || rest.starts_with('/'),
        None => false,
    }
}

fn is_ephemeral_or_store_path(path: &str) -> bool {
    FORBIDDEN_VOLATILE_PREFIXES
        .iter()
        .any(|dir| is_under_or_equal(path, dir))
}

fn is_origin_id_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')
}

fn is_valid_origin_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= FABRICO11Y_MAX_ORIGIN_ID_LEN && id.bytes().all(is_origin_id_char)
}

fn is_approved_observability_listener(addr: IpAddr) -> bool {
    match addr {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => v6.is_loopback() || v6.octets()[..6] == MESH_ULA_PREFIX,
    }
}

/// Validates `profile` and compiles a canonically ordered [`SpindleEnrollmentPlan`].
///
/// Complexity: $O(M \log M)$ over $M \le 32$ enrolled origins, $O(M)$ auxiliary space.
pub fn plan_observability_store(
    profile: &ObservabilityStoreProfile,
) -> Result<SpindleEnrollmentPlan, ObservabilityStoreRejectReason> {
    if !is_clean_absolute_path(&profile.data_root) {
        return Err(ObservabilityStoreRejectReason::InvalidDataRootPath);
    }
    if is_ephemeral_or_store_path(&profile.data_root) {
        return Err(ObservabilityStoreRejectReason::VolatileDataRoot);
    }
    if !is_under_or_equal(&profile.data_root, FABRICO11Y_CANONICAL_BASE_DIR) {
        return Err(ObservabilityStoreRejectReason::NonCanonicalDataRoot);
    }
    if !is_clean_absolute_path(&profile.reader_credential_file) {
        return Err(ObservabilityStoreRejectReason::InvalidReaderCredentialPath);
    }
    if is_ephemeral_or_store_path(&profile.reader_credential_file) {
        return Err(ObservabilityStoreRejectReason::VolatileReaderCredentialPath);
    }
    if profile.mount_is_tmpfs {
        return Err(ObservabilityStoreRejectReason::TmpfsMountForbidden);
    }
    if !profile.detached_persistent_disk {
        return Err(ObservabilityStoreRejectReason::DetachedPersistentDiskRequired);
    }
    if profile.quota_bytes == 0 {
        return Err(ObservabilityStoreRejectReason::ZeroCanonicalQuota);
    }
    if profile.projection_quota_bytes == 0 {
        return Err(ObservabilityStoreRejectReason::ZeroProjectionQuota);
    }
    if profile.listen_port == 0 {
        return Err(ObservabilityStoreRejectReason::ZeroListenPort);
    }
    if !is_approved_observability_listener(profile.listen_addr) {
        return Err(ObservabilityStoreRejectReason::UnapprovedListenAddress);
    }
    if profile.max_connections == 0 {
        return Err(ObservabilityStoreRejectReason::ZeroMaxConnections);
    }
    if profile.max_connections > FABRICO11Y_MAX_CONCURRENT_CONNECTIONS {
        return Err(ObservabilityStoreRejectReason::MaxConnectionsExceedsCap);
    }
    if profile.termination_action != SpotTerminationAction::Stop {
        return Err(ObservabilityStoreRejectReason::NonStopTerminationAction);
    }
    if profile.auto_delete_data_disk {
        return Err(ObservabilityStoreRejectReason::AutoDeleteDataDiskForbidden);
    }
    if profile.origins.is_empty() {
        return Err(ObservabilityStoreRejectReason::EmptyOriginSet);
    }
    if profile.origins.len() > FABRICO11Y_MAX_ENROLLED_ORIGINS {
        return Err(ObservabilityStoreRejectReason::TooManyOrigins);
    }

    let mut seen_origins = BTreeSet::new();
    let mut seen_creds = BTreeSet::new();
    seen_creds.insert(profile.reader_credential_file.as_str());
    for origin in &profile.origins {
        if !is_valid_origin_id(&origin.origin_id) {
            return Err(ObservabilityStoreRejectReason::InvalidOriginId);
        }
        if !is_clean_absolute_path(&origin.credential_file) {
            return Err(ObservabilityStoreRejectReason::InvalidCredentialPath);
        }
        if is_ephemeral_or_store_path(&origin.credential_file) {
            return Err(ObservabilityStoreRejectReason::VolatileCredentialPath);
        }
        if !seen_origins.insert(origin.origin_id.as_str()) {
            return Err(ObservabilityStoreRejectReason::DuplicateOriginId);
        }
        if !seen_creds.insert(origin.credential_file.as_str()) {
            return Err(ObservabilityStoreRejectReason::DuplicateCredentialPath);
        }
    }

    let mut enrolled_origins = profile.origins.clone();
    enrolled_origins.sort_by(|a, b| a.origin_id.cmp(&b.origin_id));

    let listen_endpoint = match profile.listen_addr {
        IpAddr::V4(v4) => format!("{v4}:{}", profile.listen_port),
        IpAddr::V6(v6) => format!("[{v6}]:{}", profile.listen_port),
    };

    Ok(SpindleEnrollmentPlan {
        canonical_dir: format!("{}/canonical", profile.data_root),
        projection_dir: format!("{}/projection", profile.data_root),
        telemetry_dir: format!("{}/telemetry", profile.data_root),
        reader_credential_file: profile.reader_credential_file.clone(),
        listen_endpoint,
        max_connections: profile.max_connections,
        quota_bytes: profile.quota_bytes,
        projection_quota_bytes: profile.projection_quota_bytes,
        termination_action: profile.termination_action,
        auto_delete_data_disk: profile.auto_delete_data_disk,
        enrolled_origins,
    })
}
