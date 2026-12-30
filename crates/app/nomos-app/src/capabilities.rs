//! Exhaustive 1:1 programmatic application facade for all nineteen active capabilities
//! in `docs/architecture/capabilities.toml` (ADR 0040, ADR 0041, ADR 0042, ADR 0043, ADR 0044).
//!
//! Every entry point delegates directly to its single-owner implementation in
//! `nomos-core` without redefining any domain type, state machine, or invariant.

use alloc::borrow::ToOwned;
use alloc::string::String;

use nomos_core::dataplane::{
    ColdSlabAdmission, ColdSlabBudget, ColdSlabError, ColdSlabPlan, ColdSlabWorkload,
    DataplaneFsAssessment, DataplaneStorageRole, GgufAlignmentError, GgufV3Layout, HaldaLayerSpec,
    HaldaNodeSpec, HaldaPlacementConfig, HaldaPlacementPlan, HaldaPlanError, HaldaThreeTierBudget,
    HaldaThreeTierError, HaldaThreeTierPlan, HaldaThreeTierWorkload, SeamEndpointObservation,
    SeamPlanError, SeamWiringPlan, SovereignSeamAssessment, ThreePipeAdmissionError,
    ThreePipeAdmissionPlan, ThreePipeBudget, ThreePipeExpertPlacement, admit_three_pipe_experts,
    assess_dataplane_fs, assess_sovereign_service_seam, plan_halda_placement,
    plan_halda_three_tier, plan_sovereign_seam_wiring, validate_gguf_v3_alignment,
};
use nomos_core::governor::silicon::{
    EdgeSiliconDecision, EdgeSiliconGovernor, EdgeSiliconSample, HardwareLockoutObservation,
    HardwareLockoutPreflight, HardwareLockoutReport, ManyBodyInterferenceGuard,
    ManyBodyInterferenceObservation, ManyBodyInterferenceReport, MegakernelGuardReport,
    MegakernelLaunchSpec, MegakernelOccupancyGuard, MeshEndpointAdmission,
    MeshEndpointAdmissionReport, MeshEndpointObservation, MoiricRatchetAndRealmCustody,
    MoiricRatchetCustodyObservation, MoiricRatchetCustodyReport, SiliconGovernor,
    SiliconGovernorDecision, SiliconSample, step_edge_silicon_governor, step_silicon_governor,
};
use nomos_core::id::{format_uuid_like, request_id};
use nomos_core::lease::Lease;
use nomos_core::machine::{Machine, MachineDecision};
use nomos_core::mesh::address::{MESH_ULA_CIDR, derive_node_ipv6, format_ipv6};
use nomos_core::nix::store_path::{StorePathBasename, StorePathError};
use nomos_core::observability_store::{
    CanonicalEvidenceBarrier, EvidenceBarrierObservation, EvidenceBarrierVerdict,
    ObservabilityStoreProfile, ObservabilityStoreRejectReason, SpindleEnrollmentPlan,
    plan_observability_store,
};
use nomos_core::offload::budget::{BudgetDecision, BudgetSnapshot, evaluate_admission};
use nomos_core::offload::fsm::{OffloadEffect, OffloadInput, OffloadMachine, OffloadState};
use nomos_core::resource::Digest;
use nomos_core::retry::RetryPolicy;
use nomos_core::time::ClockStamp;

/// Result of comparing two [`ClockStamp`] readings with an optional expiration deadline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockComparison {
    /// True when `now.boot_id_hash` differs from `earlier.boot_id_hash`.
    pub rebooted: bool,
    /// Nanoseconds elapsed on the same boot, or `None` after a reboot or backward reading.
    pub elapsed_boottime_ns: Option<u64>,
    /// True when `deadline` was supplied and has expired at `now`.
    pub deadline_expired: bool,
}

/// Structured outcome of evaluating a [`Lease`] against a [`ClockStamp`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeaseCheckOutcome {
    /// Lease identifier copied from [`Lease::id`].
    pub lease_id: String,
    /// Logical owner copied from [`Lease::owner`].
    pub owner: String,
    /// Monotonic fencing generation copied from [`Lease::generation`].
    pub generation: u64,
    /// Micro-USD reservation copied from [`Lease::reserved_micro_usd`].
    pub reserved_micro_usd: u64,
    /// True when the lease is stale at `now`.
    pub stale: bool,
    /// True when `now` comes from a different boot than `lease.expires`.
    pub rebooted: bool,
}

/// Deterministic retry decision computed from a [`RetryPolicy`], attempt index, and seed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryEvaluation {
    /// Evaluated zero-based attempt index.
    pub attempt: u32,
    /// Configured maximum attempts from [`RetryPolicy::max_attempts`].
    pub max_attempts: u32,
    /// True when `attempt < max_attempts`.
    pub can_retry: bool,
    /// Deterministic backoff delay in milliseconds when retryable.
    pub delay_ms: Option<u64>,
}

/// Derived deterministic non-zero 16-byte request identifier and UUID-like text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DerivedRequestId {
    /// Raw 16-byte RFC-4122-formatted identifier.
    pub bytes: [u8; 16],
    /// Lowercase `8-4-4-4-12` hex text representation.
    pub uuid_like: String,
}

/// Derived deterministic RFC 4193 mesh ULA IPv6 address for a node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DerivedMeshUla {
    /// Logical node identifier.
    pub node_id: String,
    /// 16-bit mesh site identifier.
    pub site_id: u16,
    /// Fixed Nomos `/48` ULA prefix CIDR (`fd4e:6f6d:6f73::/48`).
    pub ula_prefix_cidr: &'static str,
    /// Derived 128-bit IPv6 address bytes.
    pub ipv6: [u8; 16],
    /// Canonical RFC 5952 IPv6 address text.
    pub ipv6_text: String,
}

/// Validated Nix store path components returned by [`validate_store_path`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedStorePath {
    /// Validated `<32-char-nixbase32>-<name>` basename.
    pub basename: String,
    /// 32-character Nixbase32 digest prefix.
    pub hash: String,
    /// Derivation name following the first `-`.
    pub name: String,
    /// Canonical `/nix/store/<basename>` path.
    pub canonical_path: String,
}

/// Combined assessment and wiring plan for the Sovereign Service & Observability Seam.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SovereignSeamReport {
    /// Pure seam assessment (`Satisfied`, `Variance`, or `Indeterminate`).
    pub assessment: SovereignSeamAssessment,
    /// Deterministic wiring plan when absent endpoints can be converged.
    pub wiring_plan: Result<SeamWiringPlan, SeamPlanError>,
}

/// Advances any pure [`Machine`] by one deterministic transition step (`machine-driver`).
///
/// Complexity: delegates to `M::step` with $O(1)$ wrapper overhead in time and auxiliary space.
pub fn step_machine<M: Machine>(
    state: &M::State,
    input: M::Input,
) -> MachineDecision<M::State, M::Effect> {
    M::step(state, input)
}

/// Advances [`OffloadMachine`] by one deterministic transition step (`machine-driver`).
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
pub fn step_offload_machine(
    state: &OffloadState,
    input: OffloadInput,
) -> MachineDecision<OffloadState, OffloadEffect> {
    step_machine::<OffloadMachine>(state, input)
}

/// Compares `earlier` and `now` across suspend and reboot boundaries, optionally
/// checking `deadline` expiration (`clock-stamp`).
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
#[must_use]
pub fn compare_clock_stamps(
    earlier: ClockStamp,
    now: ClockStamp,
    deadline: Option<ClockStamp>,
) -> ClockComparison {
    ClockComparison {
        rebooted: now.is_rebooted_since(earlier),
        elapsed_boottime_ns: now.elapsed_boottime_ns(earlier),
        deadline_expired: deadline.is_some_and(|limit| limit.is_expired_at(now)),
    }
}

/// Evaluates whether `lease` is stale at `now` across suspend and reboot boundaries (`lease-staleness`).
///
/// Complexity: $O(\lvert \text{id} \rvert + \lvert \text{owner} \rvert)$ time and auxiliary space.
#[must_use]
pub fn assess_lease_staleness(lease: &Lease, now: ClockStamp) -> LeaseCheckOutcome {
    LeaseCheckOutcome {
        lease_id: lease.id.clone(),
        owner: lease.owner.clone(),
        generation: lease.generation,
        reserved_micro_usd: lease.reserved_micro_usd,
        stale: lease.is_stale(now),
        rebooted: now.is_rebooted_since(lease.expires),
    }
}

/// Evaluates micro-USD cloud offload budget admission against `snapshot` (`budget-admission`).
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
#[must_use]
pub fn evaluate_budget_admission(
    snapshot: &BudgetSnapshot,
    worst_case_uusd: u64,
    day_of_month: u32,
) -> BudgetDecision {
    evaluate_admission(snapshot, worst_case_uusd, day_of_month)
}

/// Computes deterministic exponential backoff with digest-seeded jitter (`retry-policy`).
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
#[must_use]
pub fn compute_retry_delay(policy: RetryPolicy, attempt: u32, seed: Digest) -> RetryEvaluation {
    let delay_ms = policy.delay_ms(attempt, seed);
    RetryEvaluation {
        attempt,
        max_attempts: policy.max_attempts,
        can_retry: policy.can_retry(attempt),
        delay_ms,
    }
}

/// Derives a deterministic non-zero 16-byte request identifier and UUID-like string (`request-id`).
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary space (fixed 36-byte string).
#[must_use]
pub fn derive_request_id(seed: Digest) -> DerivedRequestId {
    let bytes = request_id(seed);
    DerivedRequestId {
        bytes,
        uuid_like: format_uuid_like(bytes),
    }
}

/// Derives a deterministic RFC 4193 mesh ULA IPv6 address from `site_id` and `pubkey_digest` (`mesh-ula`).
///
/// Complexity: $O(\lvert \text{node\_id} \rvert)$ time and auxiliary space.
#[must_use]
pub fn derive_mesh_ula(node_id: &str, site_id: u16, pubkey_digest: Digest) -> DerivedMeshUla {
    let ipv6 = derive_node_ipv6(site_id, pubkey_digest);
    DerivedMeshUla {
        node_id: node_id.to_owned(),
        site_id,
        ula_prefix_cidr: MESH_ULA_CIDR,
        ipv6,
        ipv6_text: format_ipv6(ipv6),
    }
}

/// Validates either a full `/nix/store/<basename>` path or a bare `<hash>-<name>` basename (`nix-store-path`).
///
/// Complexity: $O(n)$ time and $O(n)$ auxiliary space where $n = \lvert \text{input} \rvert$.
pub fn validate_store_path(input: &str) -> Result<ParsedStorePath, StorePathError> {
    let parsed = if input.starts_with('/') {
        StorePathBasename::from_store_path(input)?
    } else {
        StorePathBasename::new(input)?
    };
    Ok(ParsedStorePath {
        basename: parsed.as_str().to_owned(),
        hash: parsed.hash().to_owned(),
        name: parsed.name().to_owned(),
        canonical_path: parsed.canonical_path(),
    })
}

/// Assesses whether an observed Linux `statfs.f_type` magic satisfies `role` (`inference-dataplane`).
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
#[must_use]
pub const fn evaluate_dataplane_fs(
    fs_magic: u64,
    has_nocow: bool,
    role: DataplaneStorageRole,
) -> DataplaneFsAssessment {
    assess_dataplane_fs(fs_magic, has_nocow, role)
}

/// Validates GGUF v3 header and per-tensor 4096-byte `O_DIRECT` alignment (`inference-dataplane`).
///
/// Complexity: $O(T)$ time where $T = \lvert \text{tensor\_offsets} \rvert$, $O(1)$ auxiliary space.
pub fn check_gguf_v3_alignment(
    layout: GgufV3Layout,
    tensor_offsets: &[u64],
) -> Result<usize, GgufAlignmentError> {
    validate_gguf_v3_alignment(layout, tensor_offsets)
}

/// Evaluates the Sovereign Service & Observability Seam and plans absent-endpoint wiring (`sovereign-service-seam`).
///
/// Complexity: $O(E)$ time over $E \le 8$ endpoints, $O(1)$ auxiliary space.
#[must_use]
pub fn evaluate_sovereign_seam(endpoints: &[SeamEndpointObservation<'_>]) -> SovereignSeamReport {
    SovereignSeamReport {
        assessment: assess_sovereign_service_seam(endpoints),
        wiring_plan: plan_sovereign_seam_wiring(endpoints),
    }
}

/// Plans deterministic three-tier (`VRAM` + `Host RAM` + `NVMe Engram`) edge placement (`halda-edge-placement`).
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
pub fn schedule_halda_three_tier(
    budget: HaldaThreeTierBudget,
    workload: HaldaThreeTierWorkload,
) -> Result<HaldaThreeTierPlan, HaldaThreeTierError> {
    plan_halda_three_tier(budget, workload)
}

/// Plans deterministic multi-node Halda-DP layer placement across heterogeneous edge nodes (`halda-edge-placement`).
///
/// Complexity: $O(L \cdot M)$ time and $O(M)$ auxiliary stack space for $L \le 128$ layers and $M \le 16$ nodes.
pub fn schedule_halda_edge(
    nodes: &[HaldaNodeSpec],
    layers: &[HaldaLayerSpec],
    config: HaldaPlacementConfig,
) -> Result<HaldaPlacementPlan, HaldaPlanError> {
    plan_halda_placement(nodes, layers, config)
}

/// Evaluates the hardware lockout preflight gate for edge inference admission (`silicon-governor`).
///
/// Complexity: $O(L)$ time where $L = \lvert \text{amd\_pstate\_epp} \rvert$, $O(1)$ auxiliary space.
#[must_use]
pub fn evaluate_silicon_preflight(obs: &HardwareLockoutObservation<'_>) -> HardwareLockoutReport {
    HardwareLockoutPreflight::evaluate(obs)
}

/// Advances [`SiliconGovernor`] by one phase/health telemetry sample (`silicon-governor`).
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
pub fn advance_silicon_governor(
    state: &mut SiliconGovernor,
    sample: &SiliconSample,
) -> SiliconGovernorDecision {
    step_silicon_governor(state, sample)
}

/// Evaluates post-Von-Neumann cold-slab (`SGNTEGRM` + `SkillEngram` + `SGNTMOE`) admission
/// with Tier 1 Top-128 hot-expert cap, `zram` isolation, and `LES`/`MTP` overlap slack (`cold-slab-admission`).
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
pub fn evaluate_cold_slab_admission(
    budget: ColdSlabBudget,
    workload: ColdSlabWorkload,
) -> Result<ColdSlabPlan, ColdSlabError> {
    ColdSlabAdmission::evaluate(budget, workload)
}

/// Evaluates persistent `SDD` megakernel occupancy deadlock and asymmetric doorbell safety (`megakernel-occupancy-guard`).
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
#[must_use]
pub fn evaluate_megakernel_occupancy(spec: &MegakernelLaunchSpec) -> MegakernelGuardReport {
    MegakernelOccupancyGuard::evaluate(spec)
}

/// Advances [`EdgeSiliconGovernor`] enforcing `1350 MHz` decode / `1695 MHz` prefill burst ratcheting,
/// `amd-pstate-epp=performance` (`1600 MHz` `FCLK`), and `SCHED_FIFO` poller priority (`edge-silicon-governor`).
///
/// Complexity: $O(\lvert e \rvert)$ time where $\lvert e \rvert$ is the `amd-pstate-epp` string length, $O(1)$ auxiliary space.
pub fn advance_edge_silicon_governor(
    state: &mut EdgeSiliconGovernor,
    sample: &EdgeSiliconSample<'_>,
) -> EdgeSiliconDecision {
    step_edge_silicon_governor(state, sample)
}

/// Evaluates single-channel DRAM many-body interference safety (`LSF`, `RCL`, `COWS`, `LAR`)
/// (`many-body-interference-guard`, ADR 0042).
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
#[must_use]
pub fn evaluate_many_body_interference(
    obs: &ManyBodyInterferenceObservation,
) -> ManyBodyInterferenceReport {
    ManyBodyInterferenceGuard::evaluate(obs)
}

/// Evaluates three-pipe (`T0` VRAM, `T1` host RAM, `T2` NVMe) MoE expert placement admission
/// (`three-pipe-expert-admission`, ADR 0042).
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
pub fn evaluate_three_pipe_expert_admission(
    budget: &ThreePipeBudget,
    placement: &ThreePipeExpertPlacement,
) -> Result<ThreePipeAdmissionPlan, ThreePipeAdmissionError> {
    admit_three_pipe_experts(budget, placement)
}

/// Evaluates private encrypted mesh and loopback serving endpoint admission and idle-park
/// readiness (`mesh-endpoint-admission`, ADR 0043).
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
#[must_use]
pub fn evaluate_mesh_endpoint_admission(
    obs: &MeshEndpointObservation,
) -> MeshEndpointAdmissionReport {
    MeshEndpointAdmission::evaluate(obs)
}

/// Evaluates Moiric candidate promotion guardrails and public-internet Realms custody invariants
/// (`moiric-ratchet-and-realm-custody`, ADR 0044).
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
#[must_use]
pub fn evaluate_moiric_ratchet_custody(
    obs: &MoiricRatchetCustodyObservation,
) -> MoiricRatchetCustodyReport {
    MoiricRatchetAndRealmCustody::evaluate(obs)
}

/// Validates and plans a declarative Google Cloud iterable `FabricO11y` observability store
/// and multi-origin `Spindle` enrollment (`observability-evidence-barrier`).
///
/// Complexity: $O(M \log M)$ time over $M \le 32$ enrolled origins, $O(M)$ auxiliary space.
pub fn plan_cloud_observability_store(
    profile: &ObservabilityStoreProfile,
) -> Result<SpindleEnrollmentPlan, ObservabilityStoreRejectReason> {
    plan_observability_store(profile)
}

/// Evaluates the fail-closed `CanonicalEvidenceBarrier` experiment claim checkability gate
/// (`observability-evidence-barrier`).
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
#[must_use]
pub fn evaluate_observability_evidence_barrier(
    obs: &EvidenceBarrierObservation,
) -> EvidenceBarrierVerdict {
    CanonicalEvidenceBarrier::verify(obs)
}
