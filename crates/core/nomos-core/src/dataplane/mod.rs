//! Pure `#![no_std]` dataplane storage assessment, `FS_IOC_FIEMAP` LBA math,
//! GGUF v3 4 KiB alignment validation, and Cezanne SMU clock decoding (ADR 0034).

pub mod gguf;
pub mod halda;
pub mod moe;
pub mod seam;
pub mod smu;
pub mod storage;

pub use gguf::{
    GGUF_MAGIC, GGUF_V3_VERSION, GgufAlignmentError, GgufV3Layout, MIN_DIRECT_ALIGN_BYTES,
    validate_gguf_v3_alignment,
};
pub use halda::{
    ColdSlabAdmission, ColdSlabBudget, ColdSlabError, ColdSlabPlan, ColdSlabWorkload,
    G15_NVME_ODIRECT_MIB_PER_S, G15_USABLE_RAM_BYTES, G15_VRAM_BUDGET_BYTES,
    HALDA_ENGRAM_PAGE_BYTES, HALDA_MAX_T1_HOT_EXPERTS, HALDA_MIB_BYTES, HALDA_PSI_BPS_SCALE,
    HaldaLayerSpec, HaldaLinkKind, HaldaNodeAllocation, HaldaNodeSpec, HaldaPlacementConfig,
    HaldaPlacementPlan, HaldaPlanError, HaldaThreeTierBudget, HaldaThreeTierError,
    HaldaThreeTierPlan, HaldaThreeTierWorkload, MAX_HALDA_LAYERS, MAX_HALDA_NODES, admit_cold_slab,
    plan_halda_placement, plan_halda_three_tier,
};
pub use moe::{
    ColdSkipDecision, ColdSkipPlan, ColdSkipPolicy, CrossoverInput, DEFAULT_IO_UTILIZATION_CAP_BPS,
    ExpertExecutionMode, ExpertId, ExpertPinCandidate, ExpertSlabCache, ExpertTier,
    GATE_WEIGHT_BPS_SCALE, KnapsackAssignment, KnapsackBudget, KnapsackExpertCandidate,
    KnapsackPlan, KnapsackTierOption, LookaheadAdmissionDecision, LookaheadAdmissionInput,
    LookaheadConfig, LookaheadPrefetchPlan, MAX_KNAPSACK_CELLS, MILLI_SCALE,
    MIN_HARDWARE_PARCEL_BYTES, MoePlanError, MoeTierBudgetInput, MoeTierPlan, PinManifestBudget,
    PinManifestPlan, ResidencyPrecisionTier, RoutedExpert, SlabAccessDecision,
    THREE_PIPE_MIN_T0_VRAM_HEADROOM_BYTES, THREE_PIPE_NVME_ALIGN_BYTES, ThreePipeAdmissionError,
    ThreePipeAdmissionPlan, ThreePipeBudget, ThreePipeExpertPlacement, admit_lookahead_prefetch,
    admit_three_pipe_experts, apply_cold_skip_policy, evaluate_cold_expert_skip,
    plan_lookahead_prefetch, plan_mixed_precision_knapsack, plan_moe_tier_budget,
    plan_variable_pin_manifest, select_expert_execution_mode,
};
pub use seam::{
    MAX_SEAM_ENDPOINTS, SeamActionKind, SeamEndpointObservation, SeamIndeterminateReason,
    SeamPlanError, SeamVarianceReason, SeamWiringPlan, SocketProbeStatus, SovereignSeamAssessment,
    SovereignServiceRole, assess_sovereign_service_seam, plan_sovereign_seam_wiring,
};
pub use smu::{
    SMU_CLOCK_MAX_MHZ, SMU_CLOCK_MIN_MHZ, SmuClockError, SmuClockFrame, decode_smu_pm_clocks,
};
pub use storage::{
    BTRFS_SUPER_MAGIC, DataplaneFsAssessment, DataplaneFsVariance, DataplaneStorageRole,
    EXT4_SUPER_MAGIC, FIEMAP_EXTENT_DELALLOC, FIEMAP_EXTENT_ENCODED, FIEMAP_EXTENT_NOT_ALIGNED,
    FIEMAP_EXTENT_SHARED, FIEMAP_EXTENT_UNKNOWN, FIEMAP_EXTENT_UNWRITTEN, FiemapError,
    FiemapExtentInput, NamespaceLbaSpan, TMPFS_MAGIC, XFS_SB_MAGIC, assess_dataplane_fs,
    translate_fiemap_extent,
};
