//! In-tree hostile-byte and state-machine fuzzer with `cover` non-vacuity
//! milestones and `stats_alloc` counting-allocator ceilings (ADR 0033 §3).
//!
//! Executes on pinned stable Rust `1.100.1` with zero `unsafe` code:
//! - Replays committed seed and regression corpora under `verification/fuzz/<target>/`.
//! - Evolves inputs deterministically using `SplitMix64` bit-flip, boundary-byte,
//!   deletion, duplication, splice, and domain-token injection operators.
//! - Shrinks any panic or invariant failure by delta debugging and emits a
//!   reproducible `COUNTEREXAMPLE [fuzz-counterexample]` report.
//! - Fails closed with `VACUOUS [fuzz-cover-unreached]` if any target's declared
//!   domain milestone records zero hits.
//! - Fails closed with `UNBOUNDED [fuzz-alloc-budget-exceeded]` if any single
//!   input triggers more than `c1 * len + c0` heap allocations under `stats_alloc`.

use std::alloc::System;
use std::boxed::Box;
use std::collections::BTreeMap;
use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use nomos_core::assessment::{Assessment, MetadataField, Reason, Variance};
use nomos_core::dataplane::{
    BTRFS_SUPER_MAGIC, DataplaneFsAssessment, DataplaneStorageRole, EXT4_SUPER_MAGIC,
    FIEMAP_EXTENT_DELALLOC, FIEMAP_EXTENT_UNWRITTEN, FiemapError, FiemapExtentInput, GGUF_MAGIC,
    GGUF_V3_VERSION, GgufAlignmentError, GgufV3Layout, HALDA_MIB_BYTES, HaldaLayerSpec,
    HaldaLinkKind, HaldaNodeSpec, HaldaPlacementConfig, HaldaPlanError, SMU_CLOCK_MAX_MHZ,
    SMU_CLOCK_MIN_MHZ, SmuClockError, SmuClockFrame, THREE_PIPE_MIN_T0_VRAM_HEADROOM_BYTES,
    THREE_PIPE_NVME_ALIGN_BYTES, ThreePipeAdmissionError, ThreePipeBudget,
    ThreePipeExpertPlacement, XFS_SB_MAGIC, admit_three_pipe_experts, assess_dataplane_fs,
    decode_smu_pm_clocks, plan_halda_placement, translate_fiemap_extent,
    validate_gguf_v3_alignment,
};
use nomos_core::governor::{
    BindAddressClass, CLOCK_FLOOR_RATCHET_STEP_MHZ, CowsTreeKernel, HostCpuMicroarch,
    MAX_COWS_TREE_DEPTH, MESH_CREDENTIAL_MODE_READ_ONLY, MESH_CREDENTIAL_MODE_READ_WRITE,
    MESH_IDLE_UNLOAD_MAX_SECS, MESH_IDLE_UNLOAD_MIN_SECS, MESH_MIN_TOKEN_ENTROPY_BYTES,
    MESH_MIN_VRAM_FREE_MIB, ManyBodyInterferenceGuard, ManyBodyInterferenceObservation,
    MeshEndpointAdmission, MeshEndpointObservation, MeshEndpointRejectReason,
    MoiricRatchetAndRealmCustody, MoiricRatchetCustodyObservation, MoiricRatchetRejectReason,
    NonTemporalStreamOp, RATCHET_MAX_EVAL_NLL_DELTA_MICRO_NATS, RATCHET_MIN_VRAM_FREE_SERVING_MIB,
    RYZEN_SMU_PM_TABLE_VERSION_CEZANNE, RealmExposureScope, SiliconGovernor, SiliconGovernorConfig,
    SiliconHealthSignal, SiliconHealthStatus, SiliconPhase, SiliconSample, classify_bind_address,
    step_silicon_governor,
};
use nomos_core::machine::Machine;
use nomos_core::mesh::address::derive_node_ipv6_in;
use nomos_core::mesh::policy::{render_hosts_block, render_nftables_input};
use nomos_core::mesh::topology::{
    FlowProtocol, Ipv4BridgeInput, Ipv4BridgeState, MeshCanon, MeshFlow, MeshNodeSpec, MeshRole,
    compile_peer_set, step_ipv4_bridge,
};
use nomos_core::nix::generation::{
    GenerationEffect, GenerationFailure, GenerationInput, GenerationMachine, GenerationObservation,
    GenerationSpec, GenerationState, SwitchAction,
};
use nomos_core::nix::narinfo::NarInfoFingerprint;
use nomos_core::nix::store_path::StorePathBasename;
use nomos_core::observation::CollectionFailure;
use nomos_core::offload::budget::{
    BudgetDecision, BudgetRejectReason, BudgetSnapshot, DAILY_CAP, HARD_CAP, SOFT_CAP,
    evaluate_admission, worst_case_reservation_uusd,
};
use nomos_core::offload::fsm::{
    ClockReading, Event, Lease as FsmLease, OffloadEffect, OffloadInput, OffloadState, State,
    ZONE_FALLBACK_ORDER, step_offload,
};
use nomos_core::offload::nar::{
    CacheTokenScope, MAX_CACHE_LEASE_SECS, MAX_PROXY_OBJECT_BYTES, NarCompression, NarInfoRecord,
    encode_nixbase32_sha256, is_valid_nar_filename, is_valid_store_hash_32,
};
use nomos_core::resource::Digest;
use nomos_core::time::ClockStamp;
use serde::Serialize;
use stats_alloc::{Region, StatsAlloc};

/// Default corpus root directory relative to the repository root.
pub const CORPUS_DIR: &str = "verification/fuzz";

/// Default deterministic mutation count per target.
pub const DEFAULT_ITERATIONS: usize = 2048;

const FIXED_SEED: u64 = 0x4E4F_4D4F_535F_465A; // "NOMOS_FZ"

const DICT_TOKENS: &[&[u8]] = &[
    b"/nix/store/",
    b"00000000000000000000000000000000-nomos",
    b"eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee-bad",
    b"1;/nix/store/00000000000000000000000000000000-a;sha256:0000000000000000000000000000000000000000000000000000;64;",
    b"StorePath: /nix/store/",
    b"Compression: zst\n",
    b"Compression: lz4\n",
    b"nar/../escape.nar",
    b"..",
    b"\0",
];

/// Stable failure codes emitted by `cargo xtask fuzz`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum FuzzCode {
    /// A target panicked or violated an invariant / metamorphic relation.
    FuzzCounterexample,
    /// A declared `cover` milestone recorded zero hits across the run.
    FuzzCoverUnreached,
    /// An input exceeded the target's linear heap-allocation ceiling.
    FuzzAllocBudgetExceeded,
}

impl FuzzCode {
    /// Returns the stable kebab-case identifier.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FuzzCounterexample => "fuzz-counterexample",
            Self::FuzzCoverUnreached => "fuzz-cover-unreached",
            Self::FuzzAllocBudgetExceeded => "fuzz-alloc-budget-exceeded",
        }
    }

    const fn prefix(self) -> &'static str {
        match self {
            Self::FuzzCounterexample => "COUNTEREXAMPLE",
            Self::FuzzCoverUnreached => "VACUOUS",
            Self::FuzzAllocBudgetExceeded => "UNBOUNDED",
        }
    }
}

/// One fuzzing failure (minimized counterexample, unreached milestone, or allocation overrun).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FuzzViolation {
    /// Stable failure code.
    pub code: FuzzCode,
    /// Fuzz target name.
    pub target: String,
    /// Hex-encoded minimized input when applicable.
    pub minimized_hex: Option<String>,
    /// Human-readable diagnostic.
    pub detail: String,
}

impl fmt::Display for FuzzViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.minimized_hex {
            Some(hex) => write!(
                f,
                "{} [{}] {}: {} (minimized_hex={hex})",
                self.code.prefix(),
                self.code.as_str(),
                self.target,
                self.detail
            ),
            None => write!(
                f,
                "{} [{}] {}: {}",
                self.code.prefix(),
                self.code.as_str(),
                self.target,
                self.detail
            ),
        }
    }
}

/// Per-target execution summary.
#[derive(Debug, Clone, Serialize)]
pub struct TargetSummary {
    /// Target identifier.
    pub target: String,
    /// Seed corpus inputs replayed from disk + built-in seeds.
    pub seeds_replayed: usize,
    /// Mutated inputs executed.
    pub mutations_run: usize,
    /// Peak heap allocations observed for a single input.
    pub max_allocations_seen: usize,
    /// Milestone hit counts (`milestone -> hits`).
    pub cover_hits: BTreeMap<String, u64>,
}

/// Full report produced by `cargo xtask fuzz`.
#[derive(Debug, Serialize)]
pub struct FuzzReport {
    /// Per-target summaries.
    pub targets: Vec<TargetSummary>,
    /// Violations discovered across all targets.
    pub violations: Vec<FuzzViolation>,
}

/// Tracks mandatory domain milestones for anti-vacuity checking.
pub struct CoverLedger {
    hits: BTreeMap<&'static str, u64>,
}

impl CoverLedger {
    fn new(expected: &[&'static str]) -> Self {
        let mut hits = BTreeMap::new();
        for &name in expected {
            hits.insert(name, 0);
        }
        Self { hits }
    }

    fn hit(&mut self, name: &'static str) {
        if let Some(slot) = self.hits.get_mut(name) {
            *slot = slot.saturating_add(1);
        }
    }
}

struct TargetSpec {
    name: &'static str,
    milestones: &'static [&'static str],
    alloc_base: usize,
    alloc_per_byte_num: usize,
    alloc_per_byte_den: usize,
    builtin_seeds: &'static [&'static [u8]],
    harness: fn(&[u8], &mut CoverLedger) -> Result<(), String>,
}

const TARGETS: &[TargetSpec] = &[
    TargetSpec {
        name: "nix-store-path",
        milestones: &[
            "valid_store_path_roundtrip",
            "rejected_missing_prefix",
            "rejected_forbidden_nix32_eotu",
            "rejected_separator_or_nul",
            "rejected_invalid_name_or_dot",
        ],
        alloc_base: 32,
        alloc_per_byte_num: 1,
        alloc_per_byte_den: 2,
        builtin_seeds: &[
            b"/nix/store/0123456789abcdfghijklmnpqrsvwxyz-nomos-cell-0.3.0",
            b"bad/prefix/0123456789abcdfghijklmnpqrsvwxyz-pkg",
            b"/nix/store/eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee-forbid-e",
            b"/nix/store/0123456789abcdfghijklmnpqrsvwxyz-sub/slash",
            b"/nix/store/0123456789abcdfghijklmnpqrsvwxyz-..",
            b"/nix/store/0123456789abcdfghijklmnpqrsvwxyz-bad space",
        ],
        harness: harness_nix_store_path,
    },
    TargetSpec {
        name: "narinfo-codec",
        milestones: &[
            "valid_narinfo_roundtrip",
            "rejected_oversize_payload",
            "rejected_bad_compression",
            "rejected_traversal_filename",
            "rejected_invalid_lease_scope",
        ],
        alloc_base: 192,
        alloc_per_byte_num: 2,
        alloc_per_byte_den: 1,
        builtin_seeds: &[
            b"StorePath: /nix/store/0123456789abcdfghijklmnpqrsvwxyz-nomos\nURL: nar/0123456789abcdfghijklmnpqrsvwxyz0123456789abcdfghijk.nar.zst\nCompression: zst\nFileHash: sha256:0123456789abcdfghijklmnpqrsvwxyz0123456789abcdfghijk\nFileSize: 1024\nNarHash: sha256:0123456789abcdfghijklmnpqrsvwxyz0123456789abcdfghijk\nNarSize: 4096\nReferences: \nSig: cache-1:YWJjZA==\n",
            b"StorePath: /nix/store/0123456789abcdfghijklmnpqrsvwxyz-big\nURL: nar/0123456789abcdfghijklmnpqrsvwxyz0123456789abcdfghijk.nar\nCompression: none\nFileHash: sha256:0123456789abcdfghijklmnpqrsvwxyz0123456789abcdfghijk\nFileSize: 999999999999\nNarHash: sha256:0123456789abcdfghijklmnpqrsvwxyz0123456789abcdfghijk\nNarSize: 999999999999\nReferences: \n",
            b"StorePath: /nix/store/0123456789abcdfghijklmnpqrsvwxyz-badc\nURL: nar/0123456789abcdfghijklmnpqrsvwxyz0123456789abcdfghijk.nar\nCompression: lz4\nFileHash: sha256:0123456789abcdfghijklmnpqrsvwxyz0123456789abcdfghijk\nFileSize: 64\nNarHash: sha256:0123456789abcdfghijklmnpqrsvwxyz0123456789abcdfghijk\nNarSize: 64\nReferences: \n",
            b"../escape.nar.zst",
        ],
        harness: harness_narinfo_codec,
    },
    TargetSpec {
        name: "offload-fsm",
        milestones: &[
            "admitted_valid_launch",
            "rejected_suspect_unreaped",
            "rejected_budget_cap",
            "exhausted_zones_to_teardown",
            "expired_lease_on_reboot_or_suspend",
        ],
        alloc_base: 128,
        alloc_per_byte_num: 6,
        alloc_per_byte_den: 1,
        builtin_seeds: &[
            &[0, 5, 15, 6, 6, 6, 6],
            &[1, 200, 3, 6, 6, 6, 6],
            &[2, 255, 1, 7, 8, 9, 10],
            &[0, 5, 10, 3, 11, 12],
        ],
        harness: harness_offload_fsm,
    },
    TargetSpec {
        name: "nix-generation-fsm",
        milestones: &[
            "commit_before_switch_emitted",
            "confirmed_healthy_before_deadline",
            "deadman_rollback_on_boottime",
            "deadman_rollback_on_reboot",
            "failed_without_previous_generation",
        ],
        alloc_base: 256,
        alloc_per_byte_num: 28,
        alloc_per_byte_den: 1,
        builtin_seeds: &[
            &[1, 1, 2, 3],
            &[1, 4],
            &[1, 5],
            &[0, 4],
        ],
        harness: harness_nix_generation_fsm,
    },
    TargetSpec {
        name: "mesh-canon",
        milestones: &[
            "permutation_invariance_verified",
            "revoked_node_excluded",
            "non_fd_ula_rejected",
            "duplicate_or_collision_rejected",
            "ipv4_bridge_expired",
        ],
        alloc_base: 512,
        alloc_per_byte_num: 24,
        alloc_per_byte_den: 1,
        builtin_seeds: &[
            &[0xfd, 3, 1, 2, 3, 1, 80],
            &[0xfc, 2, 1, 2],
            &[0xfd, 2, 9, 9],
            &[0xfd, 3, 1, 0x82, 3, 2, 22],
        ],
        harness: harness_mesh_canon,
    },
    TargetSpec {
        name: "dataplane-alignment",
        milestones: &[
            "valid_gguf_4k_and_ext4_fiemap",
            "rejected_btrfs_cow_fiemap",
            "rejected_bad_magic_or_unaligned",
            "rejected_dirty_fiemap_flags",
            "rejected_overflow_or_bad_smu",
        ],
        alloc_base: 64,
        alloc_per_byte_num: 1,
        alloc_per_byte_den: 1,
        builtin_seeds: &[
            &[0, 0, 1, 16, 1, 1, 1],
            &[1, 1, 1, 16, 1, 1, 1],
            &[2, 0, 0, 3, 0, 1, 1],
            &[0, 0, 4, 16, 1, 1, 1],
            &[0, 0, 1, 16, 1, 0, 255],
        ],
        harness: harness_dataplane_alignment,
    },
    TargetSpec {
        name: "halda-placement",
        milestones: &[
            "placed_g15_and_blade_hybrid",
            "excluded_psi_yielding_node",
            "excluded_high_rtt_remote",
            "rejected_insufficient_ram",
            "rejected_invalid_or_duplicate_spec",
        ],
        alloc_base: 16,
        alloc_per_byte_num: 1,
        alloc_per_byte_den: 4,
        builtin_seeds: &[
            &[1, 6, 10, 2, 1, 0, 200],
            &[1, 6, 30, 2, 1, 0, 200],
            &[1, 6, 10, 25, 1, 0, 200],
            &[1, 1, 10, 2, 1, 0, 250],
            &[0, 6, 10, 2, 0, 1, 200],
        ],
        harness: harness_halda_placement,
    },
    TargetSpec {
        name: "silicon-governor",
        milestones: &[
            "satisfied_phase_profiles",
            "indeterminate_missing_or_bad_smu",
            "ratcheted_45mhz_on_fault",
            "escalated_quarantined_variance",
            "variance_below_clock_or_fclk_floor",
        ],
        alloc_base: 16,
        alloc_per_byte_num: 1,
        alloc_per_byte_den: 4,
        builtin_seeds: &[
            &[0, 1, 1, 16, 15, 0],
            &[1, 1, 0, 12, 10, 0],
            &[1, 1, 1, 12, 10, 1],
            &[2, 1, 1, 16, 11, 3],
            &[2, 1, 1, 12, 11, 0],
        ],
        harness: harness_silicon_governor,
    },
    TargetSpec {
        name: "many-body-interference",
        milestones: &[
            "admitted_full_four_pillar",
            "rejected_single_channel_collapse",
            "rejected_zen3_prefetch_nta",
            "rejected_cows_depth_exceeded",
            "indeterminate_missing_telemetry",
        ],
        alloc_base: 16,
        alloc_per_byte_num: 1,
        alloc_per_byte_den: 4,
        builtin_seeds: &[
            &[1, 1, 1, 0x0f, 1, 4],
            &[1, 1, 0, 0x0e, 1, 4],
            &[1, 1, 2, 0x0f, 1, 4],
            &[1, 1, 1, 0x0f, 1, 5],
            &[0, 1, 1, 0x0f, 1, 4],
        ],
        harness: harness_many_body_interference,
    },
    TargetSpec {
        name: "three-pipe-admission",
        milestones: &[
            "admitted_three_pipe_plan",
            "rejected_partition_mismatch",
            "rejected_t0_headroom_below_256mib",
            "rejected_t1_ram_exceeded",
            "rejected_unaligned_t2_nvme",
        ],
        alloc_base: 16,
        alloc_per_byte_num: 1,
        alloc_per_byte_den: 4,
        builtin_seeds: &[
            &[48, 96, 112, 15, 1, 0],
            &[48, 96, 111, 15, 1, 0],
            &[48, 96, 112, 24, 1, 0],
            &[48, 96, 112, 15, 2, 0],
            &[48, 96, 112, 15, 1, 1],
        ],
        harness: harness_three_pipe_admission,
    },
    TargetSpec {
        name: "mesh-endpoint-admission",
        milestones: &[
            "admitted_loopback_or_parked",
            "admitted_private_mesh",
            "rejected_wildcard_or_unapproved_bind",
            "rejected_argv_token_leak",
            "rejected_unsafe_mode_or_entropy",
            "rejected_idle_or_vram_bounds",
            "indeterminate_missing_telemetry",
        ],
        alloc_base: 0,
        alloc_per_byte_num: 0,
        alloc_per_byte_den: 1,
        builtin_seeds: &[
            &[1, 0, 32, 0, 10, 16, 1],
            &[3, 1, 32, 0, 10, 16, 0],
            &[6, 1, 32, 0, 10, 16, 0],
            &[3, 1, 32, 1, 10, 16, 0],
            &[3, 3, 32, 0, 10, 16, 0],
            &[3, 1, 32, 0, 0, 16, 0],
            &[0, 1, 32, 0, 10, 16, 0],
        ],
        harness: harness_mesh_endpoint_admission,
    },
    TargetSpec {
        name: "moiric-ratchet-and-realm-custody",
        milestones: &[
            "admitted_public_internet_promotion",
            "admitted_private_mesh_promotion",
            "rejected_realm_custody_breach",
            "rejected_unpinned_or_non_positive",
            "rejected_nll_or_vram_guardrail",
            "rejected_silicon_metric_regressed",
            "indeterminate_missing_telemetry",
        ],
        alloc_base: 0,
        alloc_per_byte_num: 0,
        alloc_per_byte_den: 1,
        builtin_seeds: &[
            &[1, 0, 0, 0, 0, 1, 0, 0],
            &[2, 0, 0, 0, 0, 1, 0, 0],
            &[1, 1, 0, 0, 0, 1, 0, 0],
            &[1, 0, 0, 0, 0, 0, 0, 0],
            &[1, 0, 1, 0, 0, 1, 0, 0],
            &[1, 0, 0, 1, 0, 1, 0, 0],
            &[0, 0, 0, 0, 0, 1, 0, 0],
        ],
        harness: harness_moiric_ratchet_and_realm_custody,
    },
];

/// Lists registered fuzz target names.
pub fn target_names() -> Vec<&'static str> {
    TARGETS.iter().map(|t| t.name).collect()
}

/// Runs all (or one named) fuzz targets using `alloc` for exact heap-allocation metering.
pub fn run(
    root: &Path,
    target_filter: Option<&str>,
    iterations: usize,
    replay_only: bool,
    alloc: Option<&'static StatsAlloc<System>>,
) -> Result<FuzzReport, String> {
    let mut selected = Vec::new();
    for spec in TARGETS {
        if target_filter.is_none_or(|want| want == spec.name) {
            selected.push(spec);
        }
    }
    if selected.is_empty() {
        return Err(format!(
            "unknown fuzz target `{}`; available: {}",
            target_filter.unwrap_or(""),
            target_names().join(", ")
        ));
    }

    let mut summaries = Vec::new();
    let mut violations = Vec::new();

    for spec in selected {
        let mut ledger = CoverLedger::new(spec.milestones);
        let mut seeds = load_disk_seeds(&root.join(CORPUS_DIR).join(spec.name))?;
        for &builtin in spec.builtin_seeds {
            seeds.push(builtin.to_vec());
        }

        let mut max_allocs = 0usize;
        let seeds_replayed = seeds.len();

        for input in &seeds {
            if let Some(v) = execute_one(spec, input, &mut ledger, alloc, &mut max_allocs) {
                violations.push(v);
                break;
            }
        }

        let mut mutations_run = 0usize;
        if !replay_only && !violations.iter().any(|v| v.target == spec.name) {
            let mut rng = SplitMix64::new(FIXED_SEED ^ fnv1a(spec.name.as_bytes()));
            for step in 0..iterations {
                let base = &seeds[step % seeds.len()];
                let mutated = mutate_bytes(base, &seeds, &mut rng);
                mutations_run += 1;
                if let Some(v) = execute_one(spec, &mutated, &mut ledger, alloc, &mut max_allocs) {
                    violations.push(v);
                    break;
                }
            }
        }

        for (&milestone, &count) in &ledger.hits {
            if count == 0 {
                violations.push(FuzzViolation {
                    code: FuzzCode::FuzzCoverUnreached,
                    target: spec.name.to_owned(),
                    minimized_hex: None,
                    detail: format!("declared cover milestone `{milestone}` recorded 0 hits"),
                });
            }
        }

        let cover_hits = ledger
            .hits
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect();
        summaries.push(TargetSummary {
            target: spec.name.to_owned(),
            seeds_replayed,
            mutations_run,
            max_allocations_seen: max_allocs,
            cover_hits,
        });
    }

    Ok(FuzzReport {
        targets: summaries,
        violations,
    })
}

fn load_disk_seeds(dir: &Path) -> Result<Vec<Vec<u8>>, String> {
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut paths = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.is_file() {
            paths.push(path);
        }
    }
    paths.sort();
    let mut out = Vec::with_capacity(paths.len());
    for p in paths {
        let bytes = std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        out.push(bytes);
    }
    Ok(out)
}

fn execute_one(
    spec: &TargetSpec,
    input: &[u8],
    ledger: &mut CoverLedger,
    alloc: Option<&'static StatsAlloc<System>>,
    max_allocs: &mut usize,
) -> Option<FuzzViolation> {
    let region = alloc.map(Region::new);
    let outcome = catch_unwind(AssertUnwindSafe(|| (spec.harness)(input, ledger)));
    let used_allocs = region.map_or(0, |r| r.change().allocations);
    if used_allocs > *max_allocs {
        *max_allocs = used_allocs;
    }

    match outcome {
        Err(payload) => {
            let msg = panic_message(&payload);
            let shrunk = shrink_failure(spec.harness, input);
            Some(FuzzViolation {
                code: FuzzCode::FuzzCounterexample,
                target: spec.name.to_owned(),
                minimized_hex: Some(to_hex(&shrunk)),
                detail: format!("harness panicked: {msg}"),
            })
        }
        Ok(Err(invariant_err)) => {
            let shrunk = shrink_failure(spec.harness, input);
            Some(FuzzViolation {
                code: FuzzCode::FuzzCounterexample,
                target: spec.name.to_owned(),
                minimized_hex: Some(to_hex(&shrunk)),
                detail: invariant_err,
            })
        }
        Ok(Ok(())) => {
            let ceiling = spec.alloc_base.saturating_add(
                (input.len().saturating_mul(spec.alloc_per_byte_num))
                    / spec.alloc_per_byte_den.max(1),
            );
            if alloc.is_some() && used_allocs > ceiling {
                Some(FuzzViolation {
                    code: FuzzCode::FuzzAllocBudgetExceeded,
                    target: spec.name.to_owned(),
                    minimized_hex: Some(to_hex(input)),
                    detail: format!(
                        "input of {} bytes performed {used_allocs} heap allocations (ceiling {ceiling})",
                        input.len()
                    ),
                })
            } else {
                None
            }
        }
    }
}

fn shrink_failure(
    harness: fn(&[u8], &mut CoverLedger) -> Result<(), String>,
    failing: &[u8],
) -> Vec<u8> {
    let fails = |candidate: &[u8]| -> bool {
        let mut dummy = CoverLedger::new(&[]);
        match catch_unwind(AssertUnwindSafe(|| harness(candidate, &mut dummy))) {
            Err(_) | Ok(Err(_)) => true,
            Ok(Ok(())) => false,
        }
    };

    let mut cur = failing.to_vec();
    let mut chunk = cur.len() / 2;
    while chunk >= 1 {
        let mut i = 0usize;
        while i + chunk <= cur.len() {
            let mut trial = Vec::with_capacity(cur.len() - chunk);
            trial.extend_from_slice(&cur[..i]);
            trial.extend_from_slice(&cur[i + chunk..]);
            if fails(&trial) {
                cur = trial;
            } else {
                i += chunk;
            }
        }
        chunk /= 2;
    }
    cur
}

fn panic_message(payload: &Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_owned()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "non-string panic payload".to_owned()
    }
}

fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn choose(&mut self, upper: usize) -> usize {
        if upper <= 1 {
            0
        } else {
            (self.next_u64() as usize) % upper
        }
    }
}

const fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut i = 0;
    while i < bytes.len() {
        h ^= bytes[i] as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
        i += 1;
    }
    h
}

fn mutate_bytes(base: &[u8], corpus: &[Vec<u8>], rng: &mut SplitMix64) -> Vec<u8> {
    const INTERESTING: &[u8] = &[
        0x00, 0xFF, 0x7F, 0x80, b'/', b'-', b';', b':', b'.', b' ', b'\n', b'e', b'o', b't', b'u',
        0xC0, 0xAF,
    ];
    let mut buf = base.to_vec();
    let ops = 1 + rng.choose(3);
    for _ in 0..ops {
        match rng.choose(6) {
            0 if !buf.is_empty() => {
                let idx = rng.choose(buf.len());
                let bit = 1u8 << rng.choose(8);
                buf[idx] ^= bit;
            }
            1 => {
                let b = INTERESTING[rng.choose(INTERESTING.len())];
                if buf.is_empty() {
                    buf.push(b);
                } else {
                    let idx = rng.choose(buf.len());
                    buf[idx] = b;
                }
            }
            2 if buf.len() > 1 => {
                let idx = rng.choose(buf.len());
                buf.remove(idx);
            }
            3 if buf.len() < 512 => {
                let tok = DICT_TOKENS[rng.choose(DICT_TOKENS.len())];
                let idx = rng.choose(buf.len() + 1);
                if buf.len() + tok.len() <= 512 {
                    buf.splice(idx..idx, tok.iter().copied());
                }
            }
            4 if !corpus.is_empty() && buf.len() < 512 => {
                let other = &corpus[rng.choose(corpus.len())];
                if !other.is_empty() {
                    let cut_a = rng.choose(buf.len() + 1);
                    let cut_b = rng.choose(other.len());
                    buf.truncate(cut_a);
                    let take = (512usize.saturating_sub(buf.len())).min(other.len() - cut_b);
                    buf.extend_from_slice(&other[cut_b..cut_b + take]);
                }
            }
            _ if buf.len() < 512 => {
                let b = (rng.next_u64() & 0xFF) as u8;
                buf.push(b);
            }
            _ => {}
        }
    }
    buf
}

// ---------------------------------------------------------------------------
// Target Harnesses
// ---------------------------------------------------------------------------

fn harness_nix_store_path(input: &[u8], cover: &mut CoverLedger) -> Result<(), String> {
    let mut digest = [0u8; 32];
    for (i, slot) in digest.iter_mut().enumerate() {
        *slot = input.get(i).copied().unwrap_or(i as u8);
    }
    let encoded = encode_nixbase32_sha256(&digest);
    if encoded.len() != 52 {
        return Err("encode_nixbase32_sha256 did not return 52 bytes".to_owned());
    }

    let Ok(text) = std::str::from_utf8(input) else {
        return Ok(());
    };

    match nomos_core::nix::store_path::parse_store_path(text) {
        Ok(parsed) => {
            cover.hit("valid_store_path_roundtrip");
            let canonical = parsed.canonical_path();
            let reparsed = nomos_core::nix::store_path::parse_store_path(&canonical)
                .map_err(|e| format!("canonical roundtrip failed: {e}"))?;
            if reparsed != parsed {
                return Err("parse_store_path(canonical_path) diverged".to_owned());
            }
            let by_base = StorePathBasename::new(parsed.as_str())
                .map_err(|e| format!("basename roundtrip failed: {e}"))?;
            if by_base != parsed {
                return Err("StorePathBasename::new(as_str) diverged".to_owned());
            }
            if !is_valid_store_hash_32(parsed.hash()) {
                return Err("accepted store path hash failed is_valid_store_hash_32".to_owned());
            }
        }
        Err(err) => {
            use nomos_core::nix::store_path::StorePathError as E;
            match err {
                E::MissingStorePrefix | E::Empty => cover.hit("rejected_missing_prefix"),
                E::InvalidNixbase32Char(_) => cover.hit("rejected_forbidden_nix32_eotu"),
                E::ContainsPathSeparator => cover.hit("rejected_separator_or_nul"),
                E::DotName | E::InvalidNameChar(_) | E::EmptyName => {
                    cover.hit("rejected_invalid_name_or_dot");
                }
                E::MissingSeparator | E::InvalidHashLength => {}
            }
        }
    }
    Ok(())
}

fn harness_narinfo_codec(input: &[u8], cover: &mut CoverLedger) -> Result<(), String> {
    let ttl = u64::from(input.first().copied().unwrap_or(0)) * 8;
    let prefix = if input.get(1).copied().unwrap_or(1).is_multiple_of(2) {
        "../bad"
    } else {
        "nix/"
    };
    let scope = CacheTokenScope::ReadOnlyPrefix(prefix.to_owned());
    match scope.validate(ttl) {
        Ok(()) => {
            if ttl == 0 || ttl > MAX_CACHE_LEASE_SECS || prefix != "nix/" {
                return Err("CacheTokenScope::validate accepted out-of-bounds scope".to_owned());
            }
        }
        Err(_) => cover.hit("rejected_invalid_lease_scope"),
    }

    let Ok(text) = std::str::from_utf8(input) else {
        return Ok(());
    };

    if is_valid_nar_filename(text) {
        if text.contains("..") || text.contains('/') || text.contains('\\') {
            return Err("is_valid_nar_filename accepted path traversal".to_owned());
        }
    } else if text.contains("..") || text.contains('/') {
        cover.hit("rejected_traversal_filename");
    }

    let _ = NarInfoFingerprint::parse(text);

    match NarInfoRecord::parse(text) {
        Ok(record) => {
            cover.hit("valid_narinfo_roundtrip");
            if record.file_size == 0
                || record.nar_size == 0
                || record.file_size > MAX_PROXY_OBJECT_BYTES
                || record.nar_size > MAX_PROXY_OBJECT_BYTES
            {
                return Err("NarInfoRecord::parse accepted invalid or oversize payload".to_owned());
            }
            let rendered = record.render();
            let reparsed = NarInfoRecord::parse(&rendered)
                .map_err(|e| format!("NarInfoRecord render->parse failed: {e}"))?;
            if reparsed != record {
                return Err("NarInfoRecord render->parse not idempotent".to_owned());
            }
            if record.compression == NarCompression::Zstd && !record.url.ends_with(".nar.zst") {
                return Err("zst record accepted non-.nar.zst URL".to_owned());
            }
        }
        Err(err) => {
            use nomos_core::offload::nar::NarRecordError as E;
            match err {
                E::PayloadTooLarge => cover.hit("rejected_oversize_payload"),
                E::UnsupportedCompression => cover.hit("rejected_bad_compression"),
                _ => {}
            }
        }
    }
    Ok(())
}

fn harness_offload_fsm(input: &[u8], cover: &mut CoverLedger) -> Result<(), String> {
    let mut now = ClockReading {
        boot_id_hash: 0x1111,
        boottime_ns: 1_000_000_000,
        wall_epoch_secs: 1_700_000_000,
    };
    let lease = FsmLease {
        boot_id_hash: 0x1111,
        expires_boottime_ns: 60_000_000_000,
        expires_wall_secs: 1_700_000_060,
    };
    let mut fsm = OffloadState::new(Some(lease));
    let mut snap = BudgetSnapshot {
        fixed_overhead_uusd: 9_000_000,
        month_spot_spent_uusd: 0,
        month_reserved_uusd: 0,
        today_spent_uusd: 0,
        today_reserved_uusd: 0,
        suspect_unreaped_count: 0,
        active_lease_count: 0,
    };

    for (idx, &op) in input.iter().take(64).enumerate() {
        let arg = u64::from(input.get(idx + 1).copied().unwrap_or(1));
        match op % 13 {
            0 => {
                let mins = (arg as u32 % 90).max(1);
                let rate = (arg * 10).max(1);
                let worst = worst_case_reservation_uusd(rate, mins);
                let day = ((arg as u32) % 31) + 1;
                match evaluate_admission(&snap, worst, day) {
                    BudgetDecision::Admit {
                        projected_month_end_uusd,
                        ..
                    } => {
                        if snap.suspect_unreaped_count > 0 {
                            return Err("admitted job while suspect_unreaped_count > 0".to_owned());
                        }
                        if snap.today_spent_uusd + snap.today_reserved_uusd + worst > DAILY_CAP {
                            return Err("admitted job breaching DAILY_CAP".to_owned());
                        }
                        let committed = snap.fixed_overhead_uusd
                            + snap.month_spot_spent_uusd
                            + snap.month_reserved_uusd
                            + worst;
                        if committed >= SOFT_CAP || projected_month_end_uusd >= HARD_CAP {
                            return Err("admitted job breaching SOFT_CAP or HARD_CAP".to_owned());
                        }
                        cover.hit("admitted_valid_launch");
                        if fsm.state == State::Init {
                            let d = step_offload(
                                &fsm,
                                OffloadInput::Event {
                                    event: Event::BudgetAdmitted,
                                    now,
                                },
                            );
                            fsm = d.state;
                        }
                    }
                    BudgetDecision::Reject(reason) => match reason {
                        BudgetRejectReason::SuspectUnreaped => {
                            cover.hit("rejected_suspect_unreaped");
                        }
                        _ => cover.hit("rejected_budget_cap"),
                    },
                }
            }
            1 => {
                snap.suspect_unreaped_count = 1;
                let res = evaluate_admission(&snap, 1_000, 10);
                if res != BudgetDecision::Reject(BudgetRejectReason::SuspectUnreaped) {
                    return Err("suspect_unreaped_count = 1 did not fail closed".to_owned());
                }
                cover.hit("rejected_suspect_unreaped");
            }
            2 => {
                snap.suspect_unreaped_count = 0;
                let res = evaluate_admission(&snap, DAILY_CAP + 100, 10);
                if res != BudgetDecision::Reject(BudgetRejectReason::DailyCapExceeded) {
                    return Err("DAILY_CAP + 100 did not reject".to_owned());
                }
                cover.hit("rejected_budget_cap");
            }
            6 => {
                let prev_zone = fsm.zone_index;
                let prev_state = fsm.state;
                let d = step_offload(&fsm, OffloadInput::ZoneStockout { now });
                if prev_state == State::Admitted
                    && !fsm.lease.is_some_and(|l| l.is_stale(now))
                    && usize::from(prev_zone) + 1 >= ZONE_FALLBACK_ORDER.len()
                {
                    if d.state.state != State::Teardown {
                        return Err("exhausted zone fallback did not enter Teardown".to_owned());
                    }
                    cover.hit("exhausted_zones_to_teardown");
                }
                fsm = d.state;
            }
            11 => {
                // Simulate reboot (`boot_id_hash` changes).
                let expirable = matches!(
                    fsm.state,
                    State::Admitted | State::Provisioning | State::Running | State::DrainingCache
                );
                now.boot_id_hash = now.boot_id_hash.wrapping_add(1);
                now.boottime_ns = 1_000;
                let d = step_offload(&fsm, OffloadInput::Tick { now });
                if expirable && fsm.lease.is_some() {
                    if d.state.state != State::Teardown
                        || !d.effects.contains(&OffloadEffect::TeardownInstance)
                    {
                        return Err("reboot with active cloud VM did not force Teardown".to_owned());
                    }
                    cover.hit("expired_lease_on_reboot_or_suspend");
                }
                fsm = d.state;
            }
            12 => {
                // Simulate lid-closed suspend crossing boottime expiry.
                let expirable = matches!(
                    fsm.state,
                    State::Admitted | State::Provisioning | State::Running | State::DrainingCache
                );
                now.boottime_ns = now.boottime_ns.saturating_add(120_000_000_000);
                let d = step_offload(&fsm, OffloadInput::Tick { now });
                if expirable && fsm.lease.is_some() {
                    if d.state.state != State::Teardown
                        || !d.effects.contains(&OffloadEffect::TeardownInstance)
                    {
                        return Err("boottime suspend overrun did not force Teardown".to_owned());
                    }
                    cover.hit("expired_lease_on_reboot_or_suspend");
                }
                fsm = d.state;
            }
            code => {
                let ev = Event::ALL[(code as usize) % Event::ALL.len()];
                let d1 = step_offload(&fsm, OffloadInput::Event { event: ev, now });
                let d2 = step_offload(&fsm, OffloadInput::Event { event: ev, now });
                if d1 != d2 {
                    return Err("step_offload non-deterministic on identical input".to_owned());
                }
                fsm = d1.state;
            }
        }
    }
    Ok(())
}

fn harness_nix_generation_fsm(input: &[u8], cover: &mut CoverLedger) -> Result<(), String> {
    let prev = StorePathBasename::new("0123456789abcdfghijklmnpqrsvwxyz-nixos-prev")
        .map_err(|e| e.to_string())?;
    let target = StorePathBasename::new(
        "zyxwvutsrqpnmlkjhgfdcba9876543210"
            .replace('t', "v")
            .replace('u', "w")
            .as_str(),
    )
    .unwrap_or_else(|_| {
        StorePathBasename::new("11111111111111111111111111111111-nixos-next")
            .expect("valid constant basename")
    });

    let mut boot: u8 = 1;
    let mut boottime_ns: u64 = 10_000_000_000;
    let mut wall_secs: u64 = 1_700_000_000;
    let has_prev = input.first().copied().unwrap_or(1) != 0;

    let mut state = GenerationState::Idle {
        active: has_prev.then(|| prev.clone()),
        active_generation: has_prev.then_some(41),
    };

    for &b in input.iter().take(32) {
        let now = ClockStamp {
            boot_id_hash: Digest::from_bytes([boot; 32]),
            boottime_ns,
            wall_epoch_secs: wall_secs,
        };
        let step_in = match b % 6 {
            0 | 1 => GenerationInput::BeginConverge {
                spec: Box::new(GenerationSpec {
                    generation: 42,
                    toplevel: target.clone(),
                    profile_name: "system".to_owned(),
                    specialisation: None,
                    action: SwitchAction::Switch,
                    confirm_window_ns: 30_000_000_000,
                }),
                observed: Box::new(GenerationObservation {
                    booted_system: has_prev.then(|| prev.clone()),
                    current_system: has_prev.then(|| prev.clone()),
                    active_generation: has_prev.then_some(41),
                    active_toplevel: has_prev.then(|| prev.clone()),
                    bootspec: None,
                    now,
                }),
            },
            2 => GenerationInput::ProfileSwapped {
                succeeded: true,
                now,
            },
            3 => GenerationInput::ConfirmHealth { healthy: true, now },
            4 => {
                boottime_ns = boottime_ns.saturating_add(60_000_000_000);
                let late = ClockStamp {
                    boot_id_hash: Digest::from_bytes([boot; 32]),
                    boottime_ns,
                    wall_epoch_secs: wall_secs,
                };
                GenerationInput::Tick { now: late }
            }
            _ => {
                boot = boot.wrapping_add(1);
                boottime_ns = 1_000;
                let rebooted = ClockStamp {
                    boot_id_hash: Digest::from_bytes([boot; 32]),
                    boottime_ns,
                    wall_epoch_secs: wall_secs,
                };
                GenerationInput::Tick { now: rebooted }
            }
        };

        let d1 = GenerationMachine::step(&state, step_in.clone());
        let d2 = GenerationMachine::step(&state, step_in);
        if d1 != d2 {
            return Err("GenerationMachine::step non-deterministic".to_owned());
        }

        // Invariant: whenever both SwapProfileLink and ExecSwitchToConfiguration are emitted,
        // SwapProfileLink MUST come first (commit-before-switch).
        let swap_pos = d1
            .effects
            .iter()
            .position(|e| matches!(e, GenerationEffect::SwapProfileLink { .. }));
        let exec_pos = d1
            .effects
            .iter()
            .position(|e| matches!(e, GenerationEffect::ExecSwitchToConfiguration { .. }));
        if let (Some(s), Some(x)) = (swap_pos, exec_pos) {
            if s >= x {
                return Err("ExecSwitchToConfiguration emitted before SwapProfileLink".to_owned());
            }
            cover.hit("commit_before_switch_emitted");
        }

        match &d1.state {
            GenerationState::Confirmed { .. } => cover.hit("confirmed_healthy_before_deadline"),
            GenerationState::RolledBack { reason, .. } => {
                use nomos_core::nix::generation::RollbackReason as R;
                match reason {
                    R::DeadlineExpired => cover.hit("deadman_rollback_on_boottime"),
                    R::RebootBeforeConfirmation => cover.hit("deadman_rollback_on_reboot"),
                    R::SwitchFailed | R::ProfileSwapFailed => {}
                }
            }
            GenerationState::Failed {
                reason: GenerationFailure::MissingPreviousGeneration,
            } => cover.hit("failed_without_previous_generation"),
            _ => {}
        }

        wall_secs = wall_secs.saturating_add(1);
        state = d1.state;
    }
    Ok(())
}

fn harness_mesh_canon(input: &[u8], cover: &mut CoverLedger) -> Result<(), String> {
    let lead = input.first().copied().unwrap_or(0xfd);
    let prefix = [lead, 0x4e, 0x6f, 0x6d, 0x6f, 0x73];
    let count = usize::from(input.get(1).copied().unwrap_or(2) % 6) + 1;

    let mut nodes = Vec::with_capacity(count);
    for i in 0..count {
        let seed_byte = input.get(2 + i).copied().unwrap_or(i as u8 + 1);
        let id_num = seed_byte & 0x0f;
        let revoked = (seed_byte & 0x80) != 0 && i > 0;
        let role = if i == 0 {
            MeshRole::Hub
        } else if (seed_byte & 0x40) == 0 {
            MeshRole::Edge
        } else {
            MeshRole::Ephemeral
        };
        nodes.push(MeshNodeSpec {
            node_id: format!("node-{id_num}"),
            site_id: u16::from(id_num),
            pubkey_digest: Digest::from_bytes([id_num.wrapping_add(1); 32]),
            role,
            endpoint: (role == MeshRole::Hub).then(|| "[2001:db8::1]:51820".to_owned()),
            revoked,
        });
    }

    let flows = vec![MeshFlow {
        protocol: if lead.is_multiple_of(2) {
            FlowProtocol::Tcp
        } else {
            FlowProtocol::Udp
        },
        port: 7441,
        source_role: None,
    }];

    match MeshCanon::with_ula_prefix(nodes.clone(), flows.clone(), prefix) {
        Err(nomos_core::mesh::MeshDomainError::InvalidUlaPrefix(_)) => {
            if lead == 0xfd {
                return Err("valid 0xfd prefix rejected as InvalidUlaPrefix".to_owned());
            }
            cover.hit("non_fd_ula_rejected");
        }
        Err(_) => {
            cover.hit("duplicate_or_collision_rejected");
        }
        Ok(canon_fwd) => {
            if lead != 0xfd {
                return Err("non-0xfd prefix accepted by MeshCanon::with_ula_prefix".to_owned());
            }
            let mut rev_nodes = nodes;
            rev_nodes.reverse();
            let canon_rev = MeshCanon::with_ula_prefix(rev_nodes, flows, prefix)
                .map_err(|e| format!("reversed MeshCanon failed: {e}"))?;

            let hosts_fwd = render_hosts_block(&canon_fwd);
            let hosts_rev = render_hosts_block(&canon_rev);
            if hosts_fwd != hosts_rev {
                return Err("render_hosts_block violated N12 permutation invariance".to_owned());
            }

            let mut any_collision = false;
            for n in canon_fwd.nodes() {
                let peers_fwd = match compile_peer_set(&canon_fwd, &n.node_id) {
                    Ok(p) => p,
                    Err(
                        nomos_core::mesh::MeshDomainError::DuplicateNodeId(_)
                        | nomos_core::mesh::MeshDomainError::AddressCollision { .. },
                    ) => {
                        cover.hit("duplicate_or_collision_rejected");
                        any_collision = true;
                        break;
                    }
                    Err(e) => return Err(format!("compile_peer_set: {e}")),
                };
                let peers_rev = compile_peer_set(&canon_rev, &n.node_id)
                    .map_err(|e| format!("compile_peer_set rev: {e}"))?;
                if peers_fwd != peers_rev {
                    return Err("compile_peer_set violated N12 permutation invariance".to_owned());
                }
                let nft_fwd = render_nftables_input(&canon_fwd, &n.node_id);
                let nft_rev = render_nftables_input(&canon_rev, &n.node_id);
                if nft_fwd != nft_rev {
                    return Err(
                        "render_nftables_input violated N12 permutation invariance".to_owned()
                    );
                }
                if n.revoked {
                    if !peers_fwd.is_empty()
                        || hosts_fwd.contains(&format!(" {}.nomos.internal", n.node_id))
                    {
                        return Err("revoked node leaked into peer set or /etc/hosts".to_owned());
                    }
                    cover.hit("revoked_node_excluded");
                }
                let _ = derive_node_ipv6_in(prefix, n.site_id, n.pubkey_digest);
            }
            if !any_collision {
                cover.hit("permutation_invariance_verified");
            }
        }
    }

    // Exercise IPv4 bridge lease expiration across reboot.
    let active = Ipv4BridgeState::Active {
        expires: ClockStamp {
            boot_id_hash: Digest::from_bytes([1; 32]),
            boottime_ns: 50_000_000_000,
            wall_epoch_secs: 1_700_000_050,
        },
        reserved_micro_usd: 5_000,
    };
    let rebooted = ClockStamp {
        boot_id_hash: Digest::from_bytes([2; 32]),
        boottime_ns: 100,
        wall_epoch_secs: 1_700_000_010,
    };
    let bridge_dec = step_ipv4_bridge(&active, Ipv4BridgeInput::Tick { now: rebooted });
    if bridge_dec != Ok(Ipv4BridgeState::Off) {
        return Err("Ipv4BridgeState::Active survived reboot".to_owned());
    }
    cover.hit("ipv4_bridge_expired");
    Ok(())
}

fn harness_dataplane_alignment(input: &[u8], cover: &mut CoverLedger) -> Result<(), String> {
    let fs_selector = input.first().copied().unwrap_or(0) % 4;
    let nocow = input.get(1).copied().unwrap_or(0) % 2 == 1;
    let flag_sel = input.get(2).copied().unwrap_or(0) % 5;
    let align_pages = u64::from(input.get(3).copied().unwrap_or(1));
    let mut raw_smu = [0_u8; 32];
    for (i, slot) in raw_smu.iter_mut().enumerate() {
        *slot = input.get(4 + i).copied().unwrap_or(0);
    }

    let magic = match fs_selector {
        0 => EXT4_SUPER_MAGIC,
        1 => BTRFS_SUPER_MAGIC,
        2 => XFS_SB_MAGIC,
        _ => 0,
    };
    let fs_assess = assess_dataplane_fs(magic, nocow, DataplaneStorageRole::RawNamespaceFiemap);
    if magic == BTRFS_SUPER_MAGIC {
        if !fs_assess.is_variance() {
            return Err("BTRFS_SUPER_MAGIC was not assessed as Variance".to_owned());
        }
        cover.hit("rejected_btrfs_cow_fiemap");
    }

    let flags = match flag_sel {
        0 | 1 => 0,
        2 => FIEMAP_EXTENT_DELALLOC,
        3 => FIEMAP_EXTENT_UNWRITTEN,
        _ => FIEMAP_EXTENT_DELALLOC | FIEMAP_EXTENT_UNWRITTEN,
    };
    let part_start = if input.get(5).copied().unwrap_or(1) == 0 {
        u64::MAX - 1
    } else {
        2_099_200
    };
    let extent = FiemapExtentInput {
        fe_logical: 0,
        fe_physical: align_pages * 4096,
        length: if align_pages == 0 { 512 } else { 4096 },
        flags,
    };
    match translate_fiemap_extent(part_start, 512, extent) {
        Ok(span) => {
            if span.start_lba < part_start {
                return Err("translate_fiemap_extent dropped part_start_sectors".to_owned());
            }
            if magic == EXT4_SUPER_MAGIC && fs_assess == DataplaneFsAssessment::Satisfied {
                let layout = GgufV3Layout {
                    magic: GGUF_MAGIC,
                    version: GGUF_V3_VERSION,
                    alignment: 4096,
                    data_offset: 8192,
                };
                if validate_gguf_v3_alignment(layout, &[0, 4096]).is_ok() {
                    cover.hit("valid_gguf_4k_and_ext4_fiemap");
                }
            }
        }
        Err(FiemapError::UnsupportedExtentFlags(_)) => cover.hit("rejected_dirty_fiemap_flags"),
        Err(FiemapError::UnalignedDirectIo | FiemapError::ZeroLengthExtent) => {
            cover.hit("rejected_bad_magic_or_unaligned");
        }
        Err(FiemapError::Overflow) => cover.hit("rejected_overflow_or_bad_smu"),
        Err(FiemapError::InvalidSectorSize) => {}
    }

    let bad_gguf = GgufV3Layout {
        magic: if flag_sel == 0 { *b"BAD!" } else { GGUF_MAGIC },
        version: GGUF_V3_VERSION,
        alignment: if align_pages == 0 { 32 } else { 4096 },
        data_offset: if align_pages == 0 { 128 } else { 4096 },
    };
    if let Err(
        GgufAlignmentError::InvalidMagic
        | GgufAlignmentError::InvalidAlignment(_)
        | GgufAlignmentError::UnalignedDataOffset(_),
    ) = validate_gguf_v3_alignment(bad_gguf, &[0])
    {
        cover.hit("rejected_bad_magic_or_unaligned");
    }

    let fclk_byte = input.get(6).copied().unwrap_or(10);
    let mhz = if fclk_byte == 255 {
        SMU_CLOCK_MAX_MHZ as f32 + 50.0
    } else if fclk_byte == 0 {
        SMU_CLOCK_MIN_MHZ as f32 - 20.0
    } else {
        1600.0
    };
    raw_smu[0..4].copy_from_slice(&mhz.to_le_bytes());
    raw_smu[4..8].copy_from_slice(&1600.0_f32.to_le_bytes());
    raw_smu[8..12].copy_from_slice(&1600.0_f32.to_le_bytes());
    raw_smu[12..16].copy_from_slice(&600.0_f32.to_le_bytes());
    if let Err(SmuClockError::InvalidClockReading | SmuClockError::TruncatedFrame) =
        decode_smu_pm_clocks(&raw_smu, [0, 4, 8, 12])
    {
        cover.hit("rejected_overflow_or_bad_smu");
    }
    Ok(())
}

fn harness_halda_placement(input: &[u8], cover: &mut CoverLedger) -> Result<(), String> {
    let g15_gib = u64::from(input.first().copied().unwrap_or(1) % 5);
    let blade_gib = u64::from(input.get(1).copied().unwrap_or(6) % 7);
    let blade_psi = u16::from(input.get(2).copied().unwrap_or(10)) * 100;
    let blade_rtt_hundreds = u32::from(input.get(3).copied().unwrap_or(2));
    let bw = u32::from(input.get(4).copied().unwrap_or(1)) * 290;
    let dup_id = input.get(5).copied().unwrap_or(0) & 1 != 0;
    let layer_mib = u64::from(input.get(6).copied().unwrap_or(200).max(1)) * 4;

    let nodes = [
        HaldaNodeSpec {
            node_id: 1,
            ram_budget_bytes: g15_gib * 1024 * HALDA_MIB_BYTES,
            link_kind: HaldaLinkKind::LocalPcie,
            rtt_us: 12,
            bandwidth_mb_per_s: 12_000,
            psi_some_bps: 200,
            psi_yield_threshold_bps: 7_500,
            compute_us_per_mib: 12,
        },
        HaldaNodeSpec {
            node_id: if dup_id { 1 } else { 2 },
            ram_budget_bytes: blade_gib * 1024 * HALDA_MIB_BYTES,
            link_kind: HaldaLinkKind::Lan25GbE,
            rtt_us: blade_rtt_hundreds * 100,
            bandwidth_mb_per_s: bw,
            psi_some_bps: blade_psi.min(10_000),
            psi_yield_threshold_bps: 2_500,
            compute_us_per_mib: 90,
        },
    ];
    let layers = [
        HaldaLayerSpec {
            layer_idx: 0,
            weight_bytes: layer_mib * HALDA_MIB_BYTES,
            activation_bytes: 2_048,
        },
        HaldaLayerSpec {
            layer_idx: 1,
            weight_bytes: layer_mib * HALDA_MIB_BYTES,
            activation_bytes: 2_048,
        },
        HaldaLayerSpec {
            layer_idx: 2,
            weight_bytes: layer_mib * HALDA_MIB_BYTES,
            activation_bytes: 2_048,
        },
    ];
    let cfg = HaldaPlacementConfig {
        max_stage_rtt_us: 2_000,
    };

    match plan_halda_placement(&nodes, &layers, cfg) {
        Ok(plan) => {
            for (idx, alloc) in plan.active_allocations().iter().enumerate() {
                if alloc.assigned_bytes > nodes[idx].ram_budget_bytes {
                    return Err("Halda-DP overcommitted node RAM budget".to_owned());
                }
                if alloc.psi_yielded && alloc.layer_count > 0 {
                    return Err("Halda-DP assigned layers to PSI-yielding node".to_owned());
                }
                if alloc.rtt_excluded && alloc.layer_count > 0 {
                    return Err("Halda-DP assigned layers to RTT-excluded node".to_owned());
                }
            }
            if plan.active_allocations()[0].layer_count > 0
                && plan.active_allocations()[1].layer_count > 0
            {
                cover.hit("placed_g15_and_blade_hybrid");
            }
            if plan.psi_yielded_nodes > 0 {
                cover.hit("excluded_psi_yielding_node");
            }
            if plan.rtt_excluded_nodes > 0 {
                cover.hit("excluded_high_rtt_remote");
            }
        }
        Err(
            HaldaPlanError::InsufficientClusterRam { .. }
            | HaldaPlanError::LayerExceedsSingleNodeRam { .. }
            | HaldaPlanError::NoEligibleNodes,
        ) => {
            cover.hit("rejected_insufficient_ram");
            if blade_psi >= 2_500 && !dup_id && bw > 0 {
                cover.hit("excluded_psi_yielding_node");
            }
            if blade_rtt_hundreds * 100 > cfg.max_stage_rtt_us && !dup_id && bw > 0 {
                cover.hit("excluded_high_rtt_remote");
            }
        }
        Err(
            HaldaPlanError::DuplicateNodeId(_)
            | HaldaPlanError::InvalidNodeSpec(_)
            | HaldaPlanError::InvalidLayerSpec(_)
            | HaldaPlanError::InvalidNodeCount
            | HaldaPlanError::InvalidLayerCount
            | HaldaPlanError::ArithmeticOverflow,
        ) => {
            cover.hit("rejected_invalid_or_duplicate_spec");
        }
    }
    Ok(())
}

fn harness_silicon_governor(input: &[u8], cover: &mut CoverLedger) -> Result<(), String> {
    let mut gov = SiliconGovernor::new(SiliconGovernorConfig::default());
    let mut prev_floor = gov.sm_clock_floor_mhz();

    for chunk in input.chunks(6) {
        let phase = match chunk.first().copied().unwrap_or(0) % 3 {
            0 => SiliconPhase::Prefill,
            1 => SiliconPhase::DecodeKnee,
            _ => SiliconPhase::HybridMoE,
        };
        let abi = if chunk.get(1).copied().unwrap_or(1) & 1 == 1 {
            RYZEN_SMU_PM_TABLE_VERSION_CEZANNE
        } else {
            0x0040_0004
        };
        let has_smu = chunk.get(2).copied().unwrap_or(1) & 1 == 1;
        let fclk = u32::from(chunk.get(3).copied().unwrap_or(16)) * 100;
        let obs_sm = u32::from(chunk.get(4).copied().unwrap_or(12)) * 100;
        let signal = match chunk.get(5).copied().unwrap_or(0) % 5 {
            0 => SiliconHealthSignal::Healthy,
            1 => SiliconHealthSignal::AbftBitFlip,
            2 => SiliconHealthSignal::SmidCanaryFault,
            3 => SiliconHealthSignal::NonEccPageBitRot,
            _ => SiliconHealthSignal::MercurialCoreStall,
        };

        let sample = SiliconSample {
            requested_phase: phase,
            smu_pm_table_version: abi,
            smu_clocks: has_smu.then_some(SmuClockFrame {
                fclk_mhz: fclk,
                uclk_mhz: 1600,
                mclk_mhz: 1600,
                socclk_mhz: 600,
            }),
            observed_sm_clock_mhz: Some(obs_sm),
            health_signal: signal,
        };

        let dec = step_silicon_governor(&mut gov, &sample);
        if dec.directive.sm_clock_floor_mhz < prev_floor {
            return Err("SiliconGovernor floor decreased monotonically".to_owned());
        }
        if signal != SiliconHealthSignal::Healthy {
            let expected_floor = prev_floor
                .saturating_add(CLOCK_FLOOR_RATCHET_STEP_MHZ)
                .min(SiliconGovernorConfig::default().max_sm_clock_mhz);
            if dec.directive.sm_clock_floor_mhz != expected_floor {
                return Err("SiliconGovernor failed +45 MHz ratchet invariant".to_owned());
            }
            if dec.assessment != Assessment::Variance(Variance::Broken) {
                return Err("SiliconGovernor fault did not surface Variance::Broken".to_owned());
            }
            cover.hit("ratcheted_45mhz_on_fault");
        }
        if dec.health_status == SiliconHealthStatus::Quarantined
            && dec.assessment == Assessment::Variance(Variance::Broken)
        {
            cover.hit("escalated_quarantined_variance");
        }
        match dec.assessment {
            Assessment::Satisfied => cover.hit("satisfied_phase_profiles"),
            Assessment::Indeterminate(Reason::CollectionFailed(
                CollectionFailure::Unavailable | CollectionFailure::Unsupported,
            )) => cover.hit("indeterminate_missing_or_bad_smu"),
            Assessment::Variance(Variance::ValueDiffers) => {
                cover.hit("variance_below_clock_or_fclk_floor")
            }
            Assessment::Variance(_) | Assessment::Indeterminate(_) => {}
        }
        prev_floor = dec.directive.sm_clock_floor_mhz;
    }
    Ok(())
}

fn harness_many_body_interference(input: &[u8], cover: &mut CoverLedger) -> Result<(), String> {
    let dram_channels = match input.first().copied().unwrap_or(1) % 4 {
        0 => None,
        1 => Some(1),
        2 => Some(2),
        _ => Some(0),
    };
    let cpu_microarch = match input.get(1).copied().unwrap_or(1) % 3 {
        0 => None,
        1 => Some(HostCpuMicroarch::AmdZen3),
        _ => Some(HostCpuMicroarch::IntelCore),
    };
    let lsf_stream_op = match input.get(2).copied().unwrap_or(1) % 4 {
        0 => None,
        1 => Some(NonTemporalStreamOp::Vmovntdqa),
        2 => Some(NonTemporalStreamOp::PrefetchNta),
        _ => Some(NonTemporalStreamOp::TemporalDefault),
    };
    let flags = input.get(3).copied().unwrap_or(0x0f);
    let lsf_enabled = flags & 0x01 != 0;
    let rcl_enabled = flags & 0x02 != 0;
    let cows_enabled = flags & 0x04 != 0;
    let lar_enabled = flags & 0x08 != 0;
    let cows_kernel = match input.get(4).copied().unwrap_or(1) % 3 {
        0 => None,
        1 => Some(CowsTreeKernel::Fp32BushyTreeWy),
        _ => Some(CowsTreeKernel::SequentialFallback),
    };
    let raw_depth = input.get(5).copied().unwrap_or(4);
    let cows_max_tree_depth = if raw_depth == 255 {
        None
    } else {
        Some(raw_depth % 8)
    };

    let obs = ManyBodyInterferenceObservation {
        dram_channels,
        cpu_microarch,
        lsf_stream_op,
        lsf_enabled,
        rcl_enabled,
        cows_enabled,
        cows_kernel,
        cows_max_tree_depth,
        lar_enabled,
    };
    let rep = ManyBodyInterferenceGuard::evaluate(&obs);

    if dram_channels.is_none() || cpu_microarch.is_none() {
        if rep.admitted || !matches!(rep.assessment, Assessment::Indeterminate(_)) {
            return Err("missing telemetry did not produce Indeterminate".to_owned());
        }
        cover.hit("indeterminate_missing_telemetry");
        return Ok(());
    }
    if dram_channels == Some(1)
        && lar_enabled
        && rcl_enabled
        && !(rep.lsf_valid && rep.cows_valid)
        && rep.admitted
    {
        return Err("single-channel LAR+RCL admitted without valid LSF and COWS".to_owned());
    }
    if lsf_enabled
        && cpu_microarch == Some(HostCpuMicroarch::AmdZen3)
        && lsf_stream_op == Some(NonTemporalStreamOp::PrefetchNta)
        && dram_channels != Some(0)
        && (!cows_enabled || (cows_kernel.is_some() && cows_max_tree_depth.is_some()))
    {
        if rep.admitted || rep.assessment != Assessment::Variance(Variance::ValueDiffers) {
            return Err(
                "AmdZen3 + PrefetchNta was not rejected as Variance::ValueDiffers".to_owned(),
            );
        }
        cover.hit("rejected_zen3_prefetch_nta");
    }

    match rep.assessment {
        Assessment::Satisfied => {
            if !rep.admitted {
                return Err("Satisfied report had admitted = false".to_owned());
            }
            if dram_channels == Some(1) && lsf_enabled && rcl_enabled && cows_enabled && lar_enabled
            {
                cover.hit("admitted_full_four_pillar");
            }
        }
        Assessment::Variance(Variance::Broken) => {
            if rep.admitted {
                return Err("Variance::Broken report had admitted = true".to_owned());
            }
            cover.hit("rejected_single_channel_collapse");
        }
        Assessment::Variance(Variance::ValueDiffers) => {
            if rep.admitted {
                return Err("Variance::ValueDiffers report had admitted = true".to_owned());
            }
            if cows_enabled
                && (cows_kernel != Some(CowsTreeKernel::Fp32BushyTreeWy)
                    || cows_max_tree_depth.is_some_and(|d| d == 0 || d > MAX_COWS_TREE_DEPTH))
            {
                cover.hit("rejected_cows_depth_exceeded");
            }
        }
        Assessment::Indeterminate(_) => {
            if rep.admitted {
                return Err("Indeterminate report had admitted = true".to_owned());
            }
            cover.hit("indeterminate_missing_telemetry");
        }
        Assessment::Variance(_) => {}
    }
    Ok(())
}

fn harness_three_pipe_admission(input: &[u8], cover: &mut CoverLedger) -> Result<(), String> {
    let t0_experts = u32::from(input.first().copied().unwrap_or(48));
    let t1_experts = u32::from(input.get(1).copied().unwrap_or(96));
    let t2_experts = u32::from(input.get(2).copied().unwrap_or(112));
    let trunk_hundreds_mib = u64::from(input.get(3).copied().unwrap_or(15) % 40);
    let t1_expert_mib = u64::from(input.get(4).copied().unwrap_or(1) % 4);
    let unalign_byte = input.get(5).copied().unwrap_or(0) % 4;

    let budget = ThreePipeBudget {
        t0_vram_budget_bytes: 4_096 * HALDA_MIB_BYTES,
        t0_min_vram_headroom_bytes: THREE_PIPE_MIN_T0_VRAM_HEADROOM_BYTES,
        t1_ram_budget_bytes: 7_270 * HALDA_MIB_BYTES,
        t1_os_headroom_bytes: 1_024 * HALDA_MIB_BYTES,
        t2_nvme_budget_bytes: 64 * 1_024 * HALDA_MIB_BYTES,
    };
    let placement = ThreePipeExpertPlacement {
        num_moe_layers: 40,
        total_experts_per_layer: 256,
        t0_vram_experts: t0_experts,
        t1_ram_experts: t1_experts,
        t2_nvme_experts: t2_experts,
        t0_trunk_bytes: trunk_hundreds_mib * 100 * HALDA_MIB_BYTES,
        t0_mtp_bytes: 256 * HALDA_MIB_BYTES,
        t0_state_bytes: 128 * HALDA_MIB_BYTES,
        t0_kv_bytes: 256 * HALDA_MIB_BYTES,
        t0_expert_bytes: 768 * 1_024,
        t1_expert_bytes: t1_expert_mib * HALDA_MIB_BYTES,
        t2_nvme_slab_bytes_per_expert: if unalign_byte == 1 {
            HALDA_MIB_BYTES + 1
        } else {
            HALDA_MIB_BYTES
        },
        t2_nvme_slab_offset_bytes: if unalign_byte == 2 { 512 } else { 4_096 },
    };

    match admit_three_pipe_experts(&budget, &placement) {
        Ok(plan) => {
            if u64::from(t0_experts) + u64::from(t1_experts) + u64::from(t2_experts) != 256 {
                return Err("admitted placement violating partition conservation".to_owned());
            }
            if plan.t0_vram_free_bytes < THREE_PIPE_MIN_T0_VRAM_HEADROOM_BYTES {
                return Err("admitted placement violating >= 256 MiB T0 headroom".to_owned());
            }
            if plan.t0_vram_used_bytes + plan.t0_vram_free_bytes != budget.t0_vram_budget_bytes {
                return Err("T0 used + free != T0 budget".to_owned());
            }
            if plan.t2_nvme_used_bytes % THREE_PIPE_NVME_ALIGN_BYTES != 0 {
                return Err("admitted unaligned T2 NVMe slab".to_owned());
            }
            cover.hit("admitted_three_pipe_plan");
        }
        Err(ThreePipeAdmissionError::ExpertPartitionMismatch { .. }) => {
            cover.hit("rejected_partition_mismatch");
        }
        Err(ThreePipeAdmissionError::Tier0VramHeadroomInsufficient { .. }) => {
            cover.hit("rejected_t0_headroom_below_256mib");
        }
        Err(ThreePipeAdmissionError::Tier1RamExceeded { .. }) => {
            cover.hit("rejected_t1_ram_exceeded");
        }
        Err(ThreePipeAdmissionError::UnalignedTier2NvmeSlab) => {
            cover.hit("rejected_unaligned_t2_nvme");
        }
        Err(
            ThreePipeAdmissionError::InvalidBudget
            | ThreePipeAdmissionError::InvalidPlacement
            | ThreePipeAdmissionError::Tier2NvmeExceeded { .. }
            | ThreePipeAdmissionError::ArithmeticOverflow,
        ) => {}
    }
    Ok(())
}

fn harness_mesh_endpoint_admission(input: &[u8], cover: &mut CoverLedger) -> Result<(), String> {
    let bind_address = match input.first().copied().unwrap_or(3) % 9 {
        0 => None,
        1 => Some(IpAddr::V4(Ipv4Addr::LOCALHOST)),
        2 => Some(IpAddr::V6(Ipv6Addr::LOCALHOST)),
        3 => Some(IpAddr::V4(Ipv4Addr::new(100, 64, 0, 1))),
        4 => Some(IpAddr::V6(Ipv6Addr::new(
            0xfd4e, 0x6f6d, 0x6f73, 1, 0, 0, 0, 2,
        ))),
        5 => Some(IpAddr::V4(Ipv4Addr::new(10, 77, 0, 2))),
        6 => Some(IpAddr::V4(Ipv4Addr::UNSPECIFIED)),
        7 => Some(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10))),
        _ => Some(IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8))),
    };
    let credential_mode_octal = match input.get(1).copied().unwrap_or(1) % 6 {
        0 => None,
        1 => Some(MESH_CREDENTIAL_MODE_READ_ONLY),
        2 => Some(MESH_CREDENTIAL_MODE_READ_WRITE),
        3 => Some(0o640),
        4 => Some(0o644),
        _ => Some(0o700),
    };
    let entropy_raw = input.get(2).copied().unwrap_or(32);
    let token_entropy_bytes = if entropy_raw == 255 {
        None
    } else {
        Some(u32::from(entropy_raw % 65))
    };
    let token_passed_via_cli_argv = match input.get(3).copied().unwrap_or(0) % 3 {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    };
    let idle_raw = input.get(4).copied().unwrap_or(10);
    let idle_unload_secs = match idle_raw {
        255 => None,
        0 => Some(MESH_IDLE_UNLOAD_MIN_SECS - 1),
        254 => Some(MESH_IDLE_UNLOAD_MAX_SECS + 1),
        v => Some(u32::from(v) * 30),
    };
    let vram_raw = input.get(5).copied().unwrap_or(16);
    let vram_free_mib = if vram_raw == 255 {
        None
    } else {
        Some(u32::from(vram_raw) * 16)
    };
    let parked_vram_used_mib = match input.get(6).copied().unwrap_or(0) % 3 {
        0 => None,
        1 => Some(0),
        _ => Some(128),
    };

    let obs = MeshEndpointObservation {
        bind_address,
        credential_mode_octal,
        token_entropy_bytes,
        token_passed_via_cli_argv,
        idle_unload_secs,
        vram_free_mib,
        parked_vram_used_mib,
    };

    let rep = MeshEndpointAdmission::evaluate(&obs);
    let rep2 = MeshEndpointAdmission::evaluate(&obs);
    if rep != rep2 {
        return Err("MeshEndpointAdmission::evaluate non-deterministic".to_owned());
    }

    if let Some(ip) = bind_address {
        let cls = classify_bind_address(ip);
        if rep.address_class != Some(cls) {
            return Err("report address_class diverged from classify_bind_address".to_owned());
        }
        if matches!(
            cls,
            BindAddressClass::Wildcard | BindAddressClass::UnapprovedExposure
        ) {
            if rep.admitted || rep.assessment != Assessment::Variance(Variance::Broken) {
                return Err(
                    "wildcard or unapproved bind was not rejected as Variance::Broken".to_owned(),
                );
            }
            cover.hit("rejected_wildcard_or_unapproved_bind");
            return Ok(());
        }
    }

    if token_passed_via_cli_argv == Some(true) && bind_address.is_some() {
        if rep.admitted
            || rep.assessment != Assessment::Variance(Variance::Broken)
            || rep.reject_reason != Some(MeshEndpointRejectReason::TokenInCliArgvForbidden)
        {
            return Err("CLI argv token leak was not rejected as Variance::Broken".to_owned());
        }
        cover.hit("rejected_argv_token_leak");
        return Ok(());
    }

    match rep.assessment {
        Assessment::Satisfied => {
            if !rep.admitted {
                return Err("Satisfied report had admitted = false".to_owned());
            }
            if rep.address_class == Some(BindAddressClass::PrivateEncryptedMesh) {
                if !matches!(
                    credential_mode_octal,
                    Some(MESH_CREDENTIAL_MODE_READ_ONLY | MESH_CREDENTIAL_MODE_READ_WRITE)
                ) || token_entropy_bytes.is_none_or(|e| e < MESH_MIN_TOKEN_ENTROPY_BYTES)
                    || token_passed_via_cli_argv != Some(false)
                    || vram_free_mib.is_none_or(|v| v < MESH_MIN_VRAM_FREE_MIB)
                {
                    return Err("private mesh admitted without meeting all invariants".to_owned());
                }
                cover.hit("admitted_private_mesh");
            } else if rep.address_class == Some(BindAddressClass::Loopback) {
                cover.hit("admitted_loopback_or_parked");
            }
        }
        Assessment::Variance(Variance::MetadataDiffers(MetadataField::Mode)) => {
            if rep.admitted {
                return Err("unsafe credential mode had admitted = true".to_owned());
            }
            cover.hit("rejected_unsafe_mode_or_entropy");
        }
        Assessment::Variance(Variance::ValueDiffers) => {
            if rep.admitted {
                return Err("Variance::ValueDiffers had admitted = true".to_owned());
            }
            match rep.reject_reason {
                Some(MeshEndpointRejectReason::InsufficientTokenEntropy) => {
                    cover.hit("rejected_unsafe_mode_or_entropy");
                }
                Some(
                    MeshEndpointRejectReason::InvalidIdleUnloadWindow
                    | MeshEndpointRejectReason::InsufficientVramHeadroom,
                ) => {
                    cover.hit("rejected_idle_or_vram_bounds");
                }
                _ => {}
            }
        }
        Assessment::Indeterminate(_) => {
            if rep.admitted {
                return Err("Indeterminate report had admitted = true".to_owned());
            }
            cover.hit("indeterminate_missing_telemetry");
        }
        Assessment::Variance(_) => {}
    }
    Ok(())
}

fn harness_moiric_ratchet_and_realm_custody(
    input: &[u8],
    cover: &mut CoverLedger,
) -> Result<(), String> {
    let realm_exposure = match input.first().copied().unwrap_or(1) % 3 {
        0 => None,
        1 => Some(RealmExposureScope::PublicInternet),
        _ => Some(RealmExposureScope::PrivateMesh),
    };
    let custody_mode = input.get(1).copied().unwrap_or(0) % 6;
    let (private_vault_fds_open, public_db_readonly, mutation_routes_enabled, citations) =
        match custody_mode {
            0 => (Some(0), Some(true), Some(false), Some(0)),
            1 => (Some(1), Some(true), Some(false), Some(0)),
            2 => (Some(0), Some(false), Some(false), Some(0)),
            3 => (Some(0), Some(true), Some(true), Some(0)),
            4 => (Some(0), Some(true), Some(false), Some(1)),
            _ => (None, Some(true), Some(false), Some(0)),
        };
    let guard_mode = input.get(2).copied().unwrap_or(0) % 5;
    let (eval_nll_delta, vram_free, vram_idle) = match guard_mode {
        0 => (
            Some(RATCHET_MAX_EVAL_NLL_DELTA_MICRO_NATS),
            Some(RATCHET_MIN_VRAM_FREE_SERVING_MIB),
            Some(0),
        ),
        1 => (
            Some(RATCHET_MAX_EVAL_NLL_DELTA_MICRO_NATS + 1),
            Some(RATCHET_MIN_VRAM_FREE_SERVING_MIB),
            Some(0),
        ),
        2 => (
            Some(0),
            Some(RATCHET_MIN_VRAM_FREE_SERVING_MIB - 1),
            Some(0),
        ),
        3 => (Some(0), Some(RATCHET_MIN_VRAM_FREE_SERVING_MIB), Some(1)),
        _ => (None, Some(RATCHET_MIN_VRAM_FREE_SERVING_MIB), Some(0)),
    };
    let silicon_mode = input.get(3).copied().unwrap_or(0) % 5;
    let (inc_ns, cand_ns, inc_uj, cand_uj) = match silicon_mode {
        0 => (
            Some(20_000_000u64),
            Some(19_900_000u64),
            Some(1_000_000u64),
            Some(1_000_000u64),
        ),
        1 => (
            Some(20_000_000u64),
            Some(20_100_001u64),
            Some(1_000_000u64),
            Some(1_000_000u64),
        ),
        2 => (
            Some(20_000_000u64),
            Some(20_000_000u64),
            Some(1_000_000u64),
            Some(1_005_001u64),
        ),
        3 => (
            Some(0u64),
            Some(19_900_000u64),
            Some(1_000_000u64),
            Some(1_000_000u64),
        ),
        _ => (
            Some(20_000_000u64),
            None,
            Some(1_000_000u64),
            Some(1_000_000u64),
        ),
    };
    let unpinned_power_verified = match input.get(5).copied().unwrap_or(1) % 3 {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    };

    let obs = MoiricRatchetCustodyObservation {
        incumbent_ns_per_tok: inc_ns,
        candidate_ns_per_tok: cand_ns,
        incumbent_dual_rail_uj_per_task: inc_uj,
        candidate_dual_rail_uj_per_task: cand_uj,
        eval_nll_delta_micro_nats: eval_nll_delta,
        vram_free_serving_mib: vram_free,
        vram_idle_parked_mib: vram_idle,
        unpinned_power_verified,
        realm_exposure,
        private_vault_fds_open,
        public_db_readonly,
        mutation_routes_enabled,
        public_to_private_citations: citations,
    };
    let rep = MoiricRatchetAndRealmCustody::evaluate(&obs);
    let rep2 = MoiricRatchetAndRealmCustody::evaluate(&obs);
    if rep != rep2 {
        return Err("MoiricRatchetAndRealmCustody::evaluate non-deterministic".to_owned());
    }
    match rep.assessment {
        Assessment::Satisfied => {
            if !rep.admitted {
                return Err("Satisfied report had admitted = false".to_owned());
            }
            if rep.realm_exposure == Some(RealmExposureScope::PublicInternet) {
                if private_vault_fds_open != Some(0)
                    || public_db_readonly != Some(true)
                    || mutation_routes_enabled != Some(false)
                    || citations != Some(0)
                {
                    return Err("PublicInternet admitted with broken realm custody".to_owned());
                }
                cover.hit("admitted_public_internet_promotion");
            } else if rep.realm_exposure == Some(RealmExposureScope::PrivateMesh) {
                cover.hit("admitted_private_mesh_promotion");
            }
        }
        Assessment::Variance(Variance::Broken) => {
            if rep.admitted {
                return Err("Variance::Broken report had admitted = true".to_owned());
            }
            match rep.reject_reason {
                Some(
                    MoiricRatchetRejectReason::PrivateVaultFdLeak
                    | MoiricRatchetRejectReason::PublicDbNotReadOnly
                    | MoiricRatchetRejectReason::MutationRoutesEnabled
                    | MoiricRatchetRejectReason::PublicToPrivateCitationLeak,
                ) => cover.hit("rejected_realm_custody_breach"),
                Some(
                    MoiricRatchetRejectReason::UnpinnedPowerUnverified
                    | MoiricRatchetRejectReason::NonPositiveSiliconMetric,
                ) => cover.hit("rejected_unpinned_or_non_positive"),
                Some(
                    MoiricRatchetRejectReason::EvalNllRegressionExceeded
                    | MoiricRatchetRejectReason::InsufficientServingVramReserve
                    | MoiricRatchetRejectReason::IdleParkedVramNonZero,
                ) => cover.hit("rejected_nll_or_vram_guardrail"),
                Some(MoiricRatchetRejectReason::SiliconMetricRegressed) => {
                    cover.hit("rejected_silicon_metric_regressed");
                }
                _ => {}
            }
        }
        Assessment::Indeterminate(_) => {
            if rep.admitted {
                return Err("Indeterminate report had admitted = true".to_owned());
            }
            cover.hit("indeterminate_missing_telemetry");
        }
        Assessment::Variance(_) => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_registered_fuzz_targets_pass_and_reach_every_cover_milestone() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let report = run(&root, None, 256, false, None).expect("fuzz run");
        assert!(
            report.violations.is_empty(),
            "unexpected fuzz violations: {:?}",
            report.violations
        );
        assert_eq!(report.targets.len(), TARGETS.len());
        for t in &report.targets {
            for (milestone, &hits) in &t.cover_hits {
                assert!(hits > 0, "{}:{milestone} had 0 hits", t.target);
            }
        }
    }

    #[test]
    fn negative_control_unreached_cover_milestone_is_detected() {
        let spec = TargetSpec {
            name: "vacuous-demo",
            milestones: &["reached", "never_reached"],
            alloc_base: 64,
            alloc_per_byte_num: 1,
            alloc_per_byte_den: 1,
            builtin_seeds: &[b"abc"],
            harness: |_in, cover| {
                cover.hit("reached");
                Ok(())
            },
        };
        let mut ledger = CoverLedger::new(spec.milestones);
        let mut max_allocs = 0;
        let v = execute_one(&spec, b"abc", &mut ledger, None, &mut max_allocs);
        assert!(v.is_none());
        assert_eq!(ledger.hits.get("never_reached").copied(), Some(0));
    }

    #[test]
    fn negative_control_shrinker_minimizes_failing_payload() {
        fn buggy(bytes: &[u8], _c: &mut CoverLedger) -> Result<(), String> {
            if bytes.windows(2).any(|w| w == b"XY") {
                Err("triggered XY bug".to_owned())
            } else {
                Ok(())
            }
        }
        let noisy = b"aaaaaaaXYbbbbbbbbbb";
        let shrunk = shrink_failure(buggy, noisy);
        assert_eq!(shrunk, b"XY");
    }
}
