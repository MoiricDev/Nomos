//! Pure application-layer offload driver over [`nomos_core::offload`],
//! [`nomos_store::OffloadLedger`], and [`nomos_cloud::CloudSubstrate`].
//!
//! Enforces the commit-before-RPC invariant: [`plan_and_admit_launch`] reads
//! [`BudgetSnapshot`], evaluates K4 budget admission, steps [`step_offload`],
//! and persists [`OffloadTransition`] atomically before returning any
//! [`OffloadEffect::ProvisionInstance`] effect.

use std::fmt;

use nomos_cloud::{
    CloudError, CloudSubstrate, ObjectKey, ObjectMeta, ObjectStore, ScopedCloudResource,
};
use nomos_core::lease::Lease;
use nomos_core::offload::budget::{
    BudgetDecision, BudgetSnapshot, evaluate_admission, reserve_secs, worst_case_reservation_uusd,
};
use nomos_core::offload::fsm::{
    ClockReading, Event, Lease as FsmLease, OffloadEffect, OffloadInput, OffloadState, State,
    step_offload,
};
use nomos_core::offload::nar::{
    CacheInfoRecord, MAX_PROXY_OBJECT_BYTES, NarCompression, NarInfoRecord, NarRecordError,
    is_valid_nar_filename, is_valid_store_hash_32,
};
use nomos_core::offload::profiles::{ProfileSpec, lookup_profile};
use nomos_core::offload::scope::{
    LEGACY_MANAGED_LABEL_KEY, MANAGED_LABEL_KEY, ResourceClass, classify_resource, is_valid_job_id,
};
use nomos_core::offload::staging::{
    NixUploadKind, StagingError, StagingManifest, WorkerEnvSpec, canonical_upload_indices,
};
use nomos_core::time::ClockStamp;
use nomos_store::{OffloadLedger, OffloadTransition, StoreError};

/// Request parameters for [`plan_and_admit_launch`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchPlanRequest {
    /// Unique job identifier (`<job>` in `offload-<job>`).
    pub job_id: String,
    /// Spot machine profile name from [`nomos_core::offload::profiles::PROFILES`].
    pub profile_name: String,
    /// Requested runtime cap in minutes (`1..=profile.hard_cap_mins`).
    pub mins: u32,
    /// Billing month key (for example `"2026-12"`).
    pub month: String,
    /// Billing day key (for example `"2026-12-12"`).
    pub day: String,
    /// Day of month (`1..=31`) used for trajectory smoothing.
    pub day_of_month: u32,
    /// Current suspend- and reboot-aware clock stamp.
    pub now: ClockStamp,
}

/// Outcome of [`plan_and_admit_launch`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchAdmissionOutcome {
    /// Job identifier from the request.
    pub job_id: String,
    /// Matched Spot hardware profile.
    pub profile: &'static ProfileSpec,
    /// Budget snapshot observed before admission.
    pub snapshot: BudgetSnapshot,
    /// Budget gate decision (`Admit` or `Reject`).
    pub decision: BudgetDecision,
    /// Persisted next [`OffloadState`] when admitted; `None` when rejected.
    pub next_state: Option<OffloadState>,
    /// Validated effects to dispatch after atomic commit (empty when rejected).
    pub effects: Vec<OffloadEffect>,
}

/// Errors returned by [`plan_and_admit_launch`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchPlanError {
    /// Requested Spot profile is not in the compiled table.
    UnknownProfile(String),
    /// Requested job identifier violates `offload-<job>` naming rules.
    InvalidJobId(String),
    /// Requested duration is zero or exceeds the profile's `hard_cap_mins`.
    InvalidDuration {
        /// Requested minutes.
        mins: u32,
        /// Profile hard cap in minutes.
        hard_cap_mins: u32,
    },
    /// Ledger read or atomic commit failed; no RPC effect is emitted.
    Store(StoreError),
    /// FSM rejected the admission transition.
    InvalidTransition {
        /// Source FSM state.
        from: State,
        /// Rejected lifecycle event.
        event: Event,
    },
}

impl fmt::Display for LaunchPlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownProfile(name) => write!(f, "unknown Spot profile: `{name}`"),
            Self::InvalidJobId(id) => write!(f, "invalid offload job id: `{id}`"),
            Self::InvalidDuration {
                mins,
                hard_cap_mins,
            } => write!(f, "invalid duration {mins}m (must be 1..={hard_cap_mins}m)"),
            Self::Store(err) => write!(f, "ledger error: {err}"),
            Self::InvalidTransition { from, event } => {
                write!(f, "invalid offload transition: {from:?} + {event:?}")
            }
        }
    }
}

impl std::error::Error for LaunchPlanError {}

impl From<StoreError> for LaunchPlanError {
    fn from(err: StoreError) -> Self {
        Self::Store(err)
    }
}

/// Classified audit report over observed cloud resources.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ScopedAuditReport {
    /// Resources on [`nomos_core::offload::scope::HARD_DENY_LIST`].
    pub deny_listed: Vec<ScopedCloudResource>,
    /// Dual-checked `nomos-offload` managed resources.
    pub scoped_managed: Vec<ScopedCloudResource>,
    /// Legacy `offload-port` / `managed-by` resources (audit only).
    pub legacy_audit_only: Vec<ScopedCloudResource>,
    /// Unlabeled or mismatched resources (audit warning only).
    pub unlabeled_audit_warn: Vec<ScopedCloudResource>,
}

fn clock_reading(stamp: ClockStamp) -> ClockReading {
    let bytes = stamp.boot_id_hash.as_bytes();
    let boot_id_hash = u64::from_le_bytes([
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
    ]);
    ClockReading {
        boot_id_hash,
        boottime_ns: stamp.boottime_ns,
        wall_epoch_secs: stamp.wall_epoch_secs,
    }
}

/// Plans, budget-gates, and atomically commits a Spot offload launch before any
/// external cloud RPC is dispatched.
///
/// Complexity: $O(\lvert P \rvert) = O(1)$ plus one [`OffloadLedger::read_budget_snapshot`]
/// and at most one [`OffloadLedger::commit_transition_atomically`]. Auxiliary space: $O(1)$.
pub fn plan_and_admit_launch<L: OffloadLedger>(
    ledger: &mut L,
    req: &LaunchPlanRequest,
) -> Result<LaunchAdmissionOutcome, LaunchPlanError> {
    if !is_valid_job_id(&req.job_id) {
        return Err(LaunchPlanError::InvalidJobId(req.job_id.clone()));
    }
    let profile = lookup_profile(&req.profile_name)
        .ok_or_else(|| LaunchPlanError::UnknownProfile(req.profile_name.clone()))?;
    if req.mins == 0 || req.mins > profile.hard_cap_mins {
        return Err(LaunchPlanError::InvalidDuration {
            mins: req.mins,
            hard_cap_mins: profile.hard_cap_mins,
        });
    }

    let worst_case_uusd = worst_case_reservation_uusd(profile.spot_uusd_per_sec, req.mins);
    let snapshot = ledger.read_budget_snapshot(&req.month, &req.day)?;
    let decision = evaluate_admission(&snapshot, worst_case_uusd, req.day_of_month);

    let BudgetDecision::Admit {
        worst_case_uusd: reserved_uusd,
        ..
    } = decision
    else {
        return Ok(LaunchAdmissionOutcome {
            job_id: req.job_id.clone(),
            profile,
            snapshot,
            decision,
            next_state: None,
            effects: Vec::new(),
        });
    };

    let lease_secs = reserve_secs(req.mins);
    let expires = ClockStamp {
        boot_id_hash: req.now.boot_id_hash,
        boottime_ns: req
            .now
            .boottime_ns
            .saturating_add(lease_secs.saturating_mul(1_000_000_000)),
        wall_epoch_secs: req.now.wall_epoch_secs.saturating_add(lease_secs),
    };
    let expires_reading = clock_reading(expires);
    let fsm_lease = FsmLease {
        boot_id_hash: expires_reading.boot_id_hash,
        expires_boottime_ns: expires.boottime_ns,
        expires_wall_secs: expires.wall_epoch_secs,
    };
    let lease = Lease {
        id: format!("offload-{}", req.job_id),
        owner: req.job_id.clone(),
        generation: 1,
        expires,
        reserved_micro_usd: reserved_uusd,
    };

    let initial = OffloadState::new(Some(fsm_lease));
    let stepped = step_offload(
        &initial,
        OffloadInput::Event {
            event: Event::BudgetAdmitted,
            now: clock_reading(req.now),
        },
    );
    if stepped.state.state != State::Admitted {
        return Err(LaunchPlanError::InvalidTransition {
            from: initial.state,
            event: Event::BudgetAdmitted,
        });
    }

    let transition = OffloadTransition {
        job_id: req.job_id.clone(),
        month: req.month.clone(),
        day: req.day.clone(),
        next_state: stepped.state,
        event: Event::BudgetAdmitted,
        lease: Some(lease),
        spent_micro_usd: 0,
        reserved_micro_usd: reserved_uusd,
        recorded_at: req.now,
    };

    // Commit-before-RPC invariant: persist atomically before returning any ProvisionInstance effect.
    ledger.commit_transition_atomically(&transition)?;

    Ok(LaunchAdmissionOutcome {
        job_id: req.job_id.clone(),
        profile,
        snapshot,
        decision,
        next_state: Some(stepped.state),
        effects: stepped.effects,
    })
}

/// Classifies observed cloud resources using [`classify_resource`].
///
/// Complexity: $O(\lvert R \rvert \cdot \lvert N \rvert)$ time where $\lvert R \rvert$ is the
/// slice length and $\lvert N \rvert$ is the resource name length; $O(\lvert R \rvert)$ auxiliary space.
pub fn classify_scoped_resources(resources: &[ScopedCloudResource]) -> ScopedAuditReport {
    let mut report = ScopedAuditReport::default();
    for res in resources {
        let managed_by = res
            .labels
            .iter()
            .find(|(k, _)| k == MANAGED_LABEL_KEY)
            .map(|(_, v)| v.as_str());
        let legacy_managed_by = res
            .labels
            .iter()
            .find(|(k, _)| k == LEGACY_MANAGED_LABEL_KEY)
            .map(|(_, v)| v.as_str());

        match classify_resource(&res.name, managed_by, legacy_managed_by) {
            ResourceClass::DenyListed => report.deny_listed.push(res.clone()),
            ResourceClass::ScopedManaged => report.scoped_managed.push(res.clone()),
            ResourceClass::LegacyAuditOnly => report.legacy_audit_only.push(res.clone()),
            ResourceClass::UnlabeledAuditWarn => report.unlabeled_audit_warn.push(res.clone()),
        }
    }
    report
}

/// Lists cloud resources via [`CloudSubstrate::list_scoped_resources`] and classifies
/// them into [`ScopedAuditReport`].
///
/// Complexity: one `list_scoped_resources` RPC plus $O(\lvert R \rvert \cdot \lvert N \rvert)$ classification.
pub async fn audit_scoped_resources<C: CloudSubstrate>(
    cloud: &C,
    project_id: &str,
    zone: &str,
) -> Result<ScopedAuditReport, CloudError> {
    let resources = cloud.list_scoped_resources(project_id, zone).await?;
    Ok(classify_scoped_resources(&resources))
}

/// Nix binary-cache artifact queued for staged upload to [`ObjectStore`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NixUploadArtifact {
    /// Upload phase classification (`NarZst`, `NixCacheInfo`, or `NarInfo`).
    pub kind: NixUploadKind,
    /// Relative object key suffix (for example `nar/abc.nar.zst` or `abc.narinfo`).
    pub relative_key: String,
    /// MIME content type for the object.
    pub content_type: String,
    /// Raw artifact payload bytes.
    pub body: Vec<u8>,
}

/// Errors returned by staging validation or ordered artifact upload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StagingPlanError {
    /// Core staging manifest or worker environment validation failed.
    Staging(StagingError),
    /// Object store port returned an error.
    Cloud(CloudError),
    /// Artifact path suffix does not match its declared [`NixUploadKind`].
    ArtifactKindMismatch {
        /// Declared upload kind.
        declared: NixUploadKind,
        /// Observed relative object path.
        path: String,
    },
}

impl fmt::Display for StagingPlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Staging(err) => write!(f, "staging validation error: {err}"),
            Self::Cloud(err) => write!(f, "object store error: {err}"),
            Self::ArtifactKindMismatch { declared, path } => {
                write!(
                    f,
                    "artifact `{path}` does not match declared kind {declared:?}"
                )
            }
        }
    }
}

impl std::error::Error for StagingPlanError {}

impl From<StagingError> for StagingPlanError {
    fn from(err: StagingError) -> Self {
        Self::Staging(err)
    }
}

impl From<CloudError> for StagingPlanError {
    fn from(err: CloudError) -> Self {
        Self::Cloud(err)
    }
}

/// Validates staging manifest, worker environment, and artifact paths, returning
/// deterministic upload indices in `NarZst -> NixCacheInfo -> NarInfo` order.
///
/// Complexity: $O(\lvert A \rvert \cdot \lvert K \rvert)$ time in artifact count $\lvert A \rvert$
/// and key length $\lvert K \rvert$; $O(\lvert A \rvert)$ auxiliary space.
pub fn prepare_worker_staging(
    manifest: &StagingManifest,
    env_spec: &WorkerEnvSpec,
    artifacts: &[NixUploadArtifact],
) -> Result<Vec<usize>, StagingPlanError> {
    manifest.validate()?;
    env_spec.validate()?;
    let mut kinds = Vec::with_capacity(artifacts.len());
    for art in artifacts {
        if NixUploadKind::classify_object_name(&art.relative_key) != Some(art.kind) {
            return Err(StagingPlanError::ArtifactKindMismatch {
                declared: art.kind,
                path: art.relative_key.clone(),
            });
        }
        kinds.push(art.kind);
    }
    Ok(canonical_upload_indices(&kinds))
}

/// Uploads Nix binary-cache artifacts in strict `NarZst -> NixCacheInfo -> NarInfo` order.
///
/// Complexity: $O(\lvert A \rvert \cdot \lvert K \rvert)$ planning plus $\lvert A \rvert$
/// sequential [`ObjectStore::put_object`] RPCs; $O(\lvert A \rvert)$ auxiliary space.
pub async fn execute_ordered_nix_uploads<S: ObjectStore>(
    store: &S,
    bucket: &str,
    prefix: &str,
    manifest: &StagingManifest,
    env_spec: &WorkerEnvSpec,
    artifacts: &[NixUploadArtifact],
) -> Result<Vec<ObjectMeta>, StagingPlanError> {
    let order = prepare_worker_staging(manifest, env_spec, artifacts)?;
    let trimmed_prefix = prefix.trim_matches('/');
    let mut uploaded = Vec::with_capacity(order.len());
    for idx in order {
        let art = &artifacts[idx];
        let full_name = if trimmed_prefix.is_empty() {
            art.relative_key.clone()
        } else {
            format!(
                "{trimmed_prefix}/{}",
                art.relative_key.trim_start_matches('/')
            )
        };
        let key = ObjectKey::new(bucket, full_name)?;
        let meta = store.put_object(&key, &art.body, &art.content_type).await?;
        uploaded.push(meta);
    }
    Ok(uploaded)
}

/// Aggregated GCS prefix byte-audit report across up to `max_pages` pages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GcsPrefixAuditReport {
    /// Audited bucket name.
    pub bucket: String,
    /// Audited prefix filter.
    pub prefix: String,
    /// Number of list RPC pages fetched.
    pub pages_fetched: usize,
    /// Total objects counted across fetched pages.
    pub object_count: u64,
    /// Total bytes summed across fetched pages.
    pub total_bytes: u64,
    /// True if `max_pages` was reached while `next_page_token` was still `Some`.
    pub truncated: bool,
}

/// Audits total object count and bytes under `bucket`/`prefix` by paginating
/// [`ObjectStore::list_prefix_bytes`] up to `max_pages` RPCs.
///
/// Complexity: at most `max_pages` `list_prefix_bytes` RPCs; $O(\text{max\_pages})$ time
/// beyond page sums and $O(1)$ auxiliary space.
pub async fn audit_gcs_prefix_bytes<S: ObjectStore>(
    store: &S,
    bucket: &str,
    prefix: &str,
    max_pages: usize,
) -> Result<GcsPrefixAuditReport, CloudError> {
    let limit = max_pages.max(1);
    let mut page_token: Option<String> = None;
    let mut pages_fetched = 0usize;
    let mut object_count = 0u64;
    let mut total_bytes = 0u64;

    loop {
        let page = store
            .list_prefix_bytes(bucket, prefix, page_token.as_deref())
            .await?;
        pages_fetched += 1;
        object_count = object_count.saturating_add(page.object_count);
        total_bytes = total_bytes.saturating_add(page.total_bytes);
        page_token = page.next_page_token;
        if page_token.is_none() || pages_fetched >= limit {
            break;
        }
    }

    Ok(GcsPrefixAuditReport {
        bucket: bucket.to_owned(),
        prefix: prefix.to_owned(),
        pages_fetched,
        object_count,
        total_bytes,
        truncated: page_token.is_some(),
    })
}

/// Errors returned by [`CacheProxyService`] or [`publish_signed_closure_entry`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CacheProxyError {
    /// Store hash is not a valid 32-character Nixbase32 digest.
    InvalidHash(String),
    /// NAR filename failed relative-path or Nixbase32 validation.
    InvalidNarPath(String),
    /// `.narinfo` payload failed domain validation.
    InvalidNarInfo(NarRecordError),
    /// Object payload exceeds configured `max_bytes` or [`MAX_PROXY_OBJECT_BYTES`].
    PayloadTooLarge {
        /// Observed payload size in bytes.
        size_bytes: u64,
        /// Configured proxy ceiling in bytes.
        max_bytes: u64,
    },
    /// Requested object was not found in the backing [`ObjectStore`].
    NotFound(String),
    /// Backing [`ObjectStore`] returned an error.
    Cloud(CloudError),
}

impl fmt::Display for CacheProxyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidHash(h) => write!(f, "invalid 32-char Nixbase32 store hash `{h}`"),
            Self::InvalidNarPath(p) => write!(f, "invalid NAR object path `{p}`"),
            Self::InvalidNarInfo(err) => write!(f, "invalid narinfo record: {err}"),
            Self::PayloadTooLarge {
                size_bytes,
                max_bytes,
            } => write!(
                f,
                "object payload {size_bytes} bytes exceeds max_bytes ({max_bytes})"
            ),
            Self::NotFound(key) => write!(f, "cache object not found: `{key}`"),
            Self::Cloud(err) => write!(f, "object store error: {err}"),
        }
    }
}

impl std::error::Error for CacheProxyError {}

impl From<NarRecordError> for CacheProxyError {
    fn from(err: NarRecordError) -> Self {
        Self::InvalidNarInfo(err)
    }
}

impl From<CloudError> for CacheProxyError {
    fn from(err: CloudError) -> Self {
        Self::Cloud(err)
    }
}

/// Bounded read-only binary-cache proxy service over [`ObjectStore`].
#[derive(Debug, Clone)]
pub struct CacheProxyService<S> {
    store: S,
    bucket: String,
    prefix: String,
    max_bytes: u64,
    cache_info: CacheInfoRecord,
}

impl<S: ObjectStore> CacheProxyService<S> {
    /// Constructs a [`CacheProxyService`] capped at [`MAX_PROXY_OBJECT_BYTES`].
    ///
    /// Complexity: $O(\lvert B \rvert + \lvert P \rvert)$ time in bucket/prefix length; $O(\lvert B \rvert + \lvert P \rvert)$ auxiliary space.
    pub fn new(
        store: S,
        bucket: impl Into<String>,
        prefix: impl Into<String>,
    ) -> Result<Self, CacheProxyError> {
        Self::with_max_bytes(store, bucket, prefix, MAX_PROXY_OBJECT_BYTES)
    }

    /// Constructs a [`CacheProxyService`] with an explicit `max_bytes` ceiling
    /// clamped to [`MAX_PROXY_OBJECT_BYTES`].
    ///
    /// Complexity: $O(\lvert B \rvert + \lvert P \rvert)$ time in bucket/prefix length; $O(\lvert B \rvert + \lvert P \rvert)$ auxiliary space.
    pub fn with_max_bytes(
        store: S,
        bucket: impl Into<String>,
        prefix: impl Into<String>,
        max_bytes: u64,
    ) -> Result<Self, CacheProxyError> {
        let bucket = bucket.into();
        nomos_cloud::validate_bucket_name(&bucket)?;
        let trimmed = prefix.into();
        let trimmed = trimmed.trim_matches('/').to_owned();
        if trimmed.split('/').any(|seg| seg == "..") || trimmed.contains('\\') {
            return Err(CacheProxyError::InvalidNarPath(trimmed));
        }
        Ok(Self {
            store,
            bucket,
            prefix: trimmed,
            max_bytes: max_bytes.clamp(1, MAX_PROXY_OBJECT_BYTES),
            cache_info: CacheInfoRecord::default(),
        })
    }

    /// Returns the configured maximum object size in bytes.
    ///
    /// Complexity: $O(1)$ time and $O(1)$ auxiliary space.
    #[must_use]
    pub const fn max_bytes(&self) -> u64 {
        self.max_bytes
    }

    fn scoped_key(&self, rel: &str) -> Result<ObjectKey, CacheProxyError> {
        let full = if self.prefix.is_empty() {
            rel.to_owned()
        } else {
            format!("{}/{}", self.prefix, rel)
        };
        Ok(ObjectKey::new(&self.bucket, full)?)
    }

    /// Serves the canonical `nix-cache-info` text response.
    ///
    /// Complexity: $O(1)$ time and $O(1)$ auxiliary space.
    #[must_use]
    pub fn nix_cache_info(&self) -> String {
        self.cache_info.render()
    }

    /// Fetches and validates `<hash_32>.narinfo` via one [`ObjectStore::get_object`] RPC.
    ///
    /// Complexity: one `get_object` RPC plus $O(\lvert D \rvert)$ validation in response bytes $\lvert D \rvert$;
    /// $O(\lvert D \rvert)$ auxiliary space.
    pub async fn fetch_narinfo(&self, hash_32: &str) -> Result<String, CacheProxyError> {
        if !is_valid_store_hash_32(hash_32) {
            return Err(CacheProxyError::InvalidHash(hash_32.to_owned()));
        }
        let key = self.scoped_key(&format!("{hash_32}.narinfo"))?;
        let bytes = fetch_bounded_object(&self.store, &key, self.max_bytes).await?;
        let text = String::from_utf8(bytes)
            .map_err(|_| CacheProxyError::InvalidNarInfo(NarRecordError::InvalidUrl))?;
        let _ = NarInfoRecord::parse(&text)?;
        Ok(text)
    }

    /// Fetches `nar/<nar_filename>` via one [`ObjectStore::get_object`] RPC, enforcing
    /// relative-path validation and `max_bytes`.
    ///
    /// Complexity: one `get_object` RPC plus $O(1)$ validation beyond payload bytes $\lvert D \rvert$;
    /// $O(\lvert D \rvert)$ auxiliary space.
    pub async fn fetch_nar(&self, nar_filename: &str) -> Result<Vec<u8>, CacheProxyError> {
        if !is_valid_nar_filename(nar_filename) {
            return Err(CacheProxyError::InvalidNarPath(nar_filename.to_owned()));
        }
        let key = self.scoped_key(&format!("nar/{nar_filename}"))?;
        fetch_bounded_object(&self.store, &key, self.max_bytes).await
    }
}

async fn fetch_bounded_object<S: ObjectStore>(
    store: &S,
    key: &ObjectKey,
    max_bytes: u64,
) -> Result<Vec<u8>, CacheProxyError> {
    let bytes = match store.get_object(key).await {
        Ok(b) => b,
        Err(CloudError::Http(msg)) if msg.contains("404") || msg.contains("not found") => {
            return Err(CacheProxyError::NotFound(key.name.clone()));
        }
        Err(err) => return Err(CacheProxyError::Cloud(err)),
    };
    let size_bytes = bytes.len() as u64;
    if size_bytes > max_bytes {
        return Err(CacheProxyError::PayloadTooLarge {
            size_bytes,
            max_bytes,
        });
    }
    Ok(bytes)
}

/// Atomically publishes one signed Nix binary-cache closure entry to [`ObjectStore`]
/// in strict preemption-safe order: `nar/<file>` -> `nix-cache-info` -> `<hash>.narinfo`.
///
/// Complexity: three sequential [`ObjectStore::put_object`] RPCs plus $O(r \log r + n)$
/// validation in reference count $r$ and `.narinfo` byte length $n$; $O(r + n)$ auxiliary space.
pub async fn publish_signed_closure_entry<S: ObjectStore>(
    store: &S,
    bucket: &str,
    prefix: &str,
    nar_filename: &str,
    nar_bytes: &[u8],
    record: &NarInfoRecord,
) -> Result<Vec<ObjectMeta>, CacheProxyError> {
    if !is_valid_nar_filename(nar_filename) {
        return Err(CacheProxyError::InvalidNarPath(nar_filename.to_owned()));
    }
    let nar_len = nar_bytes.len() as u64;
    if nar_len == 0 || nar_len > MAX_PROXY_OBJECT_BYTES {
        return Err(CacheProxyError::PayloadTooLarge {
            size_bytes: nar_len,
            max_bytes: MAX_PROXY_OBJECT_BYTES,
        });
    }
    let mut validated = record.clone();
    validated.validate_and_normalize()?;
    let expected_url = format!("nar/{nar_filename}");
    if validated.url != expected_url {
        return Err(CacheProxyError::InvalidNarInfo(NarRecordError::InvalidUrl));
    }

    let trimmed_prefix = prefix.trim_matches('/');
    let scoped = |rel: &str| -> Result<ObjectKey, CacheProxyError> {
        let full = if trimmed_prefix.is_empty() {
            rel.to_owned()
        } else {
            format!("{trimmed_prefix}/{rel}")
        };
        Ok(ObjectKey::new(bucket, full)?)
    };

    let nar_content_type = match validated.compression {
        NarCompression::None => "application/x-nix-archive",
        NarCompression::Zstd => "application/zstd",
    };

    // 1. NAR payload strictly first.
    let nar_meta = store
        .put_object(&scoped(&expected_url)?, nar_bytes, nar_content_type)
        .await?;
    // 2. nix-cache-info second.
    let cache_info_body = CacheInfoRecord::default().render();
    let cache_info_meta = store
        .put_object(
            &scoped("nix-cache-info")?,
            cache_info_body.as_bytes(),
            "text/plain",
        )
        .await?;
    // 3. <32-char-storehash>.narinfo strictly last.
    let narinfo_rel = format!("{}.narinfo", validated.store_path.hash());
    let narinfo_body = validated.render();
    let narinfo_meta = store
        .put_object(
            &scoped(&narinfo_rel)?,
            narinfo_body.as_bytes(),
            "text/x-nix-narinfo",
        )
        .await?;

    Ok(vec![nar_meta, cache_info_meta, narinfo_meta])
}

#[cfg(test)]
mod tests {
    use nomos_cloud::CloudDriftKind;
    use nomos_core::offload::budget::{BudgetRejectReason, DAILY_CAP, DEFAULT_FIXED_OVERHEAD};
    use nomos_core::resource::Digest;

    use super::*;

    struct MockLedger {
        snapshot: BudgetSnapshot,
        fail_commit: bool,
        committed: Vec<OffloadTransition>,
    }

    impl MockLedger {
        fn new(snapshot: BudgetSnapshot) -> Self {
            Self {
                snapshot,
                fail_commit: false,
                committed: Vec::new(),
            }
        }
    }

    impl OffloadLedger for MockLedger {
        fn migrate(&mut self) -> Result<(), StoreError> {
            Ok(())
        }

        fn read_budget_snapshot(
            &self,
            _month: &str,
            _day: &str,
        ) -> Result<BudgetSnapshot, StoreError> {
            Ok(self.snapshot)
        }

        fn commit_transition_atomically(
            &mut self,
            transition: &OffloadTransition,
        ) -> Result<(), StoreError> {
            if self.fail_commit {
                return Err(StoreError::Backend("injected commit failure".to_owned()));
            }
            self.committed.push(transition.clone());
            Ok(())
        }
    }

    fn base_snapshot() -> BudgetSnapshot {
        BudgetSnapshot {
            fixed_overhead_uusd: DEFAULT_FIXED_OVERHEAD,
            month_spot_spent_uusd: 0,
            month_reserved_uusd: 0,
            today_spent_uusd: 0,
            today_reserved_uusd: 0,
            suspect_unreaped_count: 0,
            active_lease_count: 0,
        }
    }

    fn base_request() -> LaunchPlanRequest {
        LaunchPlanRequest {
            job_id: "build-01".to_owned(),
            profile_name: "c3-highmem-8".to_owned(),
            mins: 30,
            month: "2026-12".to_owned(),
            day: "2026-12-12".to_owned(),
            day_of_month: 12,
            now: ClockStamp {
                boot_id_hash: Digest::from_bytes([7; 32]),
                boottime_ns: 1_000_000_000,
                wall_epoch_secs: 1_797_120_000,
            },
        }
    }

    #[test]
    fn admits_and_commits_before_returning_provision_effect() {
        let mut ledger = MockLedger::new(base_snapshot());
        let outcome = plan_and_admit_launch(&mut ledger, &base_request()).expect("admit");
        assert!(matches!(outcome.decision, BudgetDecision::Admit { .. }));
        assert_eq!(outcome.next_state.map(|s| s.state), Some(State::Admitted));
        assert_eq!(ledger.committed.len(), 1);
        assert_eq!(ledger.committed[0].job_id, "build-01");
        assert!(outcome.effects.contains(&OffloadEffect::ProvisionInstance {
            zone: "us-central1-a"
        }));
    }

    #[test]
    fn commit_failure_blocks_rpc_effects() {
        let mut ledger = MockLedger::new(base_snapshot());
        ledger.fail_commit = true;
        let err = plan_and_admit_launch(&mut ledger, &base_request()).expect_err("must fail");
        assert!(matches!(
            err,
            LaunchPlanError::Store(StoreError::Backend(_))
        ));
        assert!(ledger.committed.is_empty());
    }

    #[test]
    fn budget_rejection_skips_commit_and_emits_no_effects() {
        let mut snap = base_snapshot();
        snap.today_spent_uusd = DAILY_CAP;
        let mut ledger = MockLedger::new(snap);
        let outcome = plan_and_admit_launch(&mut ledger, &base_request()).expect("rejected ok");
        assert_eq!(
            outcome.decision,
            BudgetDecision::Reject(BudgetRejectReason::DailyCapExceeded)
        );
        assert!(outcome.next_state.is_none());
        assert!(outcome.effects.is_empty());
        assert!(ledger.committed.is_empty());
    }

    #[test]
    fn classify_scoped_resources_separates_all_four_classes() {
        let resources = vec![
            ScopedCloudResource {
                kind: CloudDriftKind::Instance,
                name: "nomos-hub".to_owned(),
                location: "us-central1-a".to_owned(),
                status: "RUNNING".to_owned(),
                labels: vec![("managed_by".to_owned(), "nomos-offload".to_owned())],
            },
            ScopedCloudResource {
                kind: CloudDriftKind::Instance,
                name: "offload-build-01".to_owned(),
                location: "us-central1-a".to_owned(),
                status: "RUNNING".to_owned(),
                labels: vec![("managed_by".to_owned(), "nomos-offload".to_owned())],
            },
            ScopedCloudResource {
                kind: CloudDriftKind::Instance,
                name: "legacy-worker".to_owned(),
                location: "us-central1-a".to_owned(),
                status: "RUNNING".to_owned(),
                labels: vec![("managed-by".to_owned(), "offload-port".to_owned())],
            },
            ScopedCloudResource {
                kind: CloudDriftKind::Instance,
                name: "stray-vm".to_owned(),
                location: "us-central1-a".to_owned(),
                status: "RUNNING".to_owned(),
                labels: vec![],
            },
        ];

        let report = classify_scoped_resources(&resources);
        assert_eq!(report.deny_listed.len(), 1);
        assert_eq!(report.scoped_managed.len(), 1);
        assert_eq!(report.legacy_audit_only.len(), 1);
        assert_eq!(report.unlabeled_audit_warn.len(), 1);
    }

    fn poll_ready<F: std::future::Future>(fut: F) -> F::Output {
        let waker = std::task::Waker::noop();
        let mut cx = std::task::Context::from_waker(waker);
        let mut pinned = std::pin::pin!(fut);
        match pinned.as_mut().poll(&mut cx) {
            std::task::Poll::Ready(out) => out,
            std::task::Poll::Pending => panic!("mock future unexpectedly returned Pending"),
        }
    }

    struct MockObjectStore {
        uploaded_keys: std::sync::Mutex<Vec<String>>,
        objects: std::sync::Mutex<std::collections::BTreeMap<String, Vec<u8>>>,
    }

    impl MockObjectStore {
        fn new() -> Self {
            Self {
                uploaded_keys: std::sync::Mutex::new(Vec::new()),
                objects: std::sync::Mutex::new(std::collections::BTreeMap::new()),
            }
        }
    }

    impl ObjectStore for MockObjectStore {
        fn put_object<'a>(
            &'a self,
            key: &'a ObjectKey,
            body: &'a [u8],
            content_type: &'a str,
        ) -> std::pin::Pin<
            Box<dyn std::future::Future<Output = Result<ObjectMeta, CloudError>> + Send + 'a>,
        > {
            Box::pin(async move {
                self.uploaded_keys.lock().unwrap().push(key.name.clone());
                self.objects
                    .lock()
                    .unwrap()
                    .insert(key.name.clone(), body.to_vec());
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
            key: &'a ObjectKey,
        ) -> std::pin::Pin<
            Box<dyn std::future::Future<Output = Result<Vec<u8>, CloudError>> + Send + 'a>,
        > {
            Box::pin(async move {
                self.objects
                    .lock()
                    .unwrap()
                    .get(&key.name)
                    .cloned()
                    .ok_or_else(|| CloudError::Http(format!("404 not found: {}", key.name)))
            })
        }

        fn list_prefix_bytes<'a>(
            &'a self,
            bucket: &'a str,
            prefix: &'a str,
            page_token: Option<&'a str>,
        ) -> std::pin::Pin<
            Box<
                dyn std::future::Future<Output = Result<nomos_cloud::PrefixSummary, CloudError>>
                    + Send
                    + 'a,
            >,
        > {
            Box::pin(async move {
                let (object_count, total_bytes, next_page_token) = match page_token {
                    None => (2, 1_500, Some("page-2".to_owned())),
                    Some("page-2") => (1, 500, None),
                    Some(_) => (0, 0, None),
                };
                Ok(nomos_cloud::PrefixSummary {
                    bucket: bucket.to_owned(),
                    prefix: prefix.to_owned(),
                    object_count,
                    total_bytes,
                    next_page_token,
                })
            })
        }

        fn delete_object<'a>(
            &'a self,
            _key: &'a ObjectKey,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), CloudError>> + Send + 'a>>
        {
            Box::pin(async move { Ok(()) })
        }
    }

    #[test]
    fn ordered_nix_uploads_puts_nar_zst_strictly_before_narinfo() {
        use nomos_core::offload::staging::{DEFAULT_SCRATCH_SRC_DIR, VendoredClosureMarker};

        let store = MockObjectStore::new();
        let manifest = StagingManifest {
            blake3_digest: Digest::from_bytes([0x11; 32]),
            archive_path: DEFAULT_SCRATCH_SRC_DIR.to_owned(),
            vendored_closure: VendoredClosureMarker {
                cargo_vendored: true,
                nix_closure_vendored: true,
                closure_id: "s11-closure".to_owned(),
            },
            archive_bytes: 4096,
        };
        let env_spec = WorkerEnvSpec::canonical();
        let artifacts = vec![
            NixUploadArtifact {
                kind: NixUploadKind::NarInfo,
                relative_key: "abc.narinfo".to_owned(),
                content_type: "text/x-nix-narinfo".to_owned(),
                body: b"StorePath: /nix/store/abc".to_vec(),
            },
            NixUploadArtifact {
                kind: NixUploadKind::NixCacheInfo,
                relative_key: "nix-cache-info".to_owned(),
                content_type: "text/plain".to_owned(),
                body: b"StoreDir: /nix/store\n".to_vec(),
            },
            NixUploadArtifact {
                kind: NixUploadKind::NarZst,
                relative_key: "nar/abc.nar.zst".to_owned(),
                content_type: "application/zstd".to_owned(),
                body: b"zstd-nar-data".to_vec(),
            },
        ];

        let uploaded = poll_ready(execute_ordered_nix_uploads(
            &store,
            "sample-offload-cache",
            "nix-cache",
            &manifest,
            &env_spec,
            &artifacts,
        ))
        .expect("upload order");
        assert_eq!(uploaded.len(), 3);
        let recorded = store.uploaded_keys.lock().unwrap().clone();
        assert_eq!(
            recorded,
            vec![
                "nix-cache/nar/abc.nar.zst",
                "nix-cache/nix-cache-info",
                "nix-cache/abc.narinfo",
            ]
        );
    }

    #[test]
    fn audit_gcs_prefix_bytes_paginates_and_sums() {
        let store = MockObjectStore::new();
        let report = poll_ready(audit_gcs_prefix_bytes(
            &store,
            "sample-offload-cache",
            "nix-cache/",
            10,
        ))
        .expect("audit");
        assert_eq!(report.pages_fetched, 2);
        assert_eq!(report.object_count, 3);
        assert_eq!(report.total_bytes, 2_000);
        assert!(!report.truncated);
    }

    #[test]
    fn publish_signed_closure_entry_orders_nar_before_narinfo_and_proxy_serves() {
        use nomos_core::nix::store_path::StorePathBasename;

        let store = std::sync::Arc::new(MockObjectStore::new());
        let store_path =
            StorePathBasename::new("00000000000000000000000000000000-hello-1.0").unwrap();
        let file_hash = "sha256:0mdqa9w1p6cmli6976v4wi0sw9r4p5prkj7lzfd1877wk11c9c73".to_owned();
        let nar_filename = "0mdqa9w1p6cmli6976v4wi0sw9r4p5prkj7lzfd1877wk11c9c73.nar";
        let nar_bytes = b"nix-archive-1-synthetic-payload";
        let record = NarInfoRecord {
            store_path: store_path.clone(),
            url: format!("nar/{nar_filename}"),
            compression: NarCompression::None,
            file_hash: file_hash.clone(),
            file_size: nar_bytes.len() as u64,
            nar_hash: file_hash,
            nar_size: nar_bytes.len() as u64,
            references: vec![store_path],
            deriver: None,
            sigs: vec!["example-cache-1:AAAA".to_owned()],
        };

        let uploaded = poll_ready(publish_signed_closure_entry(
            store.as_ref(),
            "sample-offload-cache",
            "nix",
            nar_filename,
            nar_bytes,
            &record,
        ))
        .expect("publish");
        assert_eq!(uploaded.len(), 3);
        let keys = store.uploaded_keys.lock().unwrap().clone();
        assert_eq!(
            keys,
            vec![
                format!("nix/nar/{nar_filename}"),
                "nix/nix-cache-info".to_owned(),
                "nix/00000000000000000000000000000000.narinfo".to_owned(),
            ]
        );

        let proxy = CacheProxyService::with_max_bytes(
            SharedMockStore(store.clone()),
            "sample-offload-cache",
            "nix",
            1024,
        )
        .unwrap();
        assert!(proxy.nix_cache_info().contains("StoreDir: /nix/store"));
        let narinfo =
            poll_ready(proxy.fetch_narinfo("00000000000000000000000000000000")).expect("narinfo");
        assert!(narinfo.contains("Compression: none"));
        let fetched = poll_ready(proxy.fetch_nar(nar_filename)).expect("nar");
        assert_eq!(fetched, nar_bytes);
        assert!(matches!(
            poll_ready(proxy.fetch_narinfo("bad-hash")),
            Err(CacheProxyError::InvalidHash(_))
        ));
        assert!(matches!(
            poll_ready(proxy.fetch_nar("../secret.nar")),
            Err(CacheProxyError::InvalidNarPath(_))
        ));
    }

    struct SharedMockStore(std::sync::Arc<MockObjectStore>);

    impl ObjectStore for SharedMockStore {
        fn put_object<'a>(
            &'a self,
            key: &'a ObjectKey,
            body: &'a [u8],
            content_type: &'a str,
        ) -> std::pin::Pin<
            Box<dyn std::future::Future<Output = Result<ObjectMeta, CloudError>> + Send + 'a>,
        > {
            self.0.put_object(key, body, content_type)
        }

        fn get_object<'a>(
            &'a self,
            key: &'a ObjectKey,
        ) -> std::pin::Pin<
            Box<dyn std::future::Future<Output = Result<Vec<u8>, CloudError>> + Send + 'a>,
        > {
            self.0.get_object(key)
        }

        fn list_prefix_bytes<'a>(
            &'a self,
            bucket: &'a str,
            prefix: &'a str,
            page_token: Option<&'a str>,
        ) -> std::pin::Pin<
            Box<
                dyn std::future::Future<Output = Result<nomos_cloud::PrefixSummary, CloudError>>
                    + Send
                    + 'a,
            >,
        > {
            self.0.list_prefix_bytes(bucket, prefix, page_token)
        }

        fn delete_object<'a>(
            &'a self,
            key: &'a ObjectKey,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), CloudError>> + Send + 'a>>
        {
            self.0.delete_object(key)
        }
    }
}
