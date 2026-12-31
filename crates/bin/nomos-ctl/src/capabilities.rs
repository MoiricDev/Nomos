//! Exhaustive composable capability subcommands and `nomos-ctl capabilities` manifest (ADR 0040, ADR 0041, ADR 0042, ADR 0043, ADR 0044).

use std::net::IpAddr;

use nomos_app::capabilities::{
    advance_edge_silicon_governor, advance_silicon_governor, assess_lease_staleness,
    check_gguf_v3_alignment, compare_clock_stamps, compute_retry_delay, derive_request_id,
    evaluate_budget_admission, evaluate_cold_slab_admission, evaluate_dataplane_fs,
    evaluate_many_body_interference, evaluate_megakernel_occupancy,
    evaluate_mesh_endpoint_admission, evaluate_moiric_ratchet_custody,
    evaluate_observability_evidence_barrier, evaluate_silicon_preflight, evaluate_sovereign_seam,
    evaluate_three_pipe_expert_admission, plan_cloud_observability_store, schedule_halda_edge,
    schedule_halda_three_tier, step_offload_machine, validate_store_path,
};
use nomos_core::assessment::{Assessment, Reason, Variance};
use nomos_core::dataplane::{
    ColdSlabBudget, ColdSlabError, ColdSlabWorkload, DataplaneFsAssessment, DataplaneFsVariance,
    DataplaneStorageRole, G15_NVME_ODIRECT_MIB_PER_S, G15_USABLE_RAM_BYTES, G15_VRAM_BUDGET_BYTES,
    GGUF_MAGIC, GGUF_V3_VERSION, GgufV3Layout, HALDA_ENGRAM_PAGE_BYTES, HALDA_MAX_T1_HOT_EXPERTS,
    HALDA_MIB_BYTES, HaldaLayerSpec, HaldaLinkKind, HaldaNodeSpec, HaldaPlacementConfig,
    HaldaThreeTierBudget, HaldaThreeTierError, HaldaThreeTierWorkload, SeamActionKind,
    SeamEndpointObservation, SeamIndeterminateReason, SeamPlanError, SeamVarianceReason,
    SmuClockFrame, SocketProbeStatus, SovereignSeamAssessment, SovereignServiceRole,
    THREE_PIPE_MIN_T0_VRAM_HEADROOM_BYTES, ThreePipeAdmissionError, ThreePipeBudget,
    ThreePipeExpertPlacement,
};
use nomos_core::governor::silicon::{
    BindAddressClass, CowsTreeKernel, EXPECTED_PHYSICAL_RAM_8GIB_BYTES, EdgeSiliconGovernor,
    EdgeSiliconGovernorConfig, EdgeSiliconSample, GpuComputeClass, HardwareLockoutObservation,
    HostCpuMicroarch, ManyBodyInterferenceObservation, ManyBodyRejectReason,
    MegakernelDoorbellMode, MegakernelLaunchSpec, MegakernelRejectReason, MeshEndpointObservation,
    MeshEndpointRejectReason, MoiricRatchetCustodyObservation, MoiricRatchetRejectReason,
    NonTemporalStreamOp, PollerSchedulingPolicy, RYZEN_SMU_PM_TABLE_VERSION_CEZANNE,
    RealmExposureScope, RecommendedTensorMode, SiliconGovernor, SiliconGovernorConfig,
    SiliconHealthSignal, SiliconHealthStatus, SiliconPhase, SiliconSample, TensorPrecisionMode,
};
use nomos_core::lease::Lease;
use nomos_core::observability_store::{
    EvidenceBarrierObservation, ObservabilityStoreProfile, SpindleOriginSpec, SpotTerminationAction,
};
use nomos_core::offload::budget::{BudgetDecision, BudgetSnapshot};
use nomos_core::offload::fsm::{
    ClockReading, Event, Lease as FsmLease, OffloadInput, OffloadState, State,
};
use nomos_core::resource::Digest;
use nomos_core::retry::RetryPolicy;
use nomos_core::time::ClockStamp;
use serde_json::{Value, json};

use crate::CliError;
use crate::io::{IoOptions, parse_format, read_input_json};
use crate::{effect_label, set_once, take_flag_value};

/// Parsed capability-oriented composable subcommands (ADR 0040).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CapabilityCommand {
    /// Emit the machine-readable manifest of all twelve active capabilities.
    Capabilities,
    /// Step `OffloadMachine` via JSON input.
    MachineStep {
        /// JSON input source (`"-"` for `stdin` or path).
        input: String,
    },
    /// Compare two `ClockStamp` readings and an optional deadline via JSON input.
    ClockCompare {
        /// JSON input source (`"-"` for `stdin` or path).
        input: String,
    },
    /// Check suspend/reboot staleness of a `Lease` at `now` via JSON input.
    LeaseCheck {
        /// JSON input source (`"-"` for `stdin` or path).
        input: String,
    },
    /// Evaluate stateless micro-USD offload budget admission via JSON input.
    BudgetAdmit {
        /// JSON input source (`"-"` for `stdin` or path).
        input: String,
    },
    /// Evaluate deterministic retry backoff policy via JSON input.
    RetryDecide {
        /// JSON input source (`"-"` for `stdin` or path).
        input: String,
    },
    /// Derive a deterministic 16-byte RFC-4122-formatted request ID.
    RequestIdDerive {
        /// Optional 64-hex seed digest passed directly as a CLI flag.
        seed_hex: Option<String>,
        /// Optional JSON input source containing `seed_hex`.
        input: Option<String>,
    },
    /// Validate and parse a Nix store path or basename.
    NixParseStorePath {
        /// Optional store path passed directly as `--path`.
        path: Option<String>,
        /// Optional JSON input source containing `path`.
        input: Option<String>,
    },
    /// Assess a Linux filesystem magic against a dataplane storage role.
    DataplaneAssessFs {
        /// JSON input source (`"-"` for `stdin` or path).
        input: String,
    },
    /// Validate GGUF v3 header and per-tensor 4096-byte direct-I/O alignment.
    DataplaneValidateGguf {
        /// JSON input source (`"-"` for `stdin` or path).
        input: String,
    },
    /// Admit a three-pipe (`T0` VRAM, `T1` host RAM, `T2` NVMe) MoE expert placement (ADR 0042).
    DataplaneAdmitThreePipe {
        /// JSON input source (`"-"` for `stdin` or path).
        input: String,
    },
    /// Assess the Sovereign Service & Observability Seam and emit wiring actions.
    SeamPlan {
        /// JSON input source (`"-"` for `stdin` or path).
        input: String,
    },
    /// Plan 3-tier (`VRAM` + `Host RAM` + `NVMe Engram`) edge placement (native or Signet JSON).
    HaldaPlanThreeTier {
        /// JSON input source (`"-"` for `stdin` or path).
        input: String,
    },
    /// Plan multi-node Halda-DP layer placement across heterogeneous edge nodes.
    HaldaPlan {
        /// JSON input source (`"-"` for `stdin` or path).
        input: String,
    },
    /// Admit post-Von-Neumann cold-expert NVMe slabs (`SGNTEGRM` + `SkillEngram` + `SGNTMOE`, ADR 0041).
    HaldaAdmitColdSlab {
        /// JSON input source (`"-"` for `stdin` or path).
        input: String,
    },
    /// Evaluate hardware lockout preflight (native or Anvil lockout probe JSON).
    SiliconPreflight {
        /// JSON input source (`"-"` for `stdin` or path).
        input: String,
    },
    /// Advance the phase-aware Silicon Governor FSM by one sample.
    SiliconGovern {
        /// JSON input source (`"-"` for `stdin` or path).
        input: String,
    },
    /// Guard a persistent `SDD` megakernel launch against occupancy deadlock and PCIe spin-poll (ADR 0041).
    SiliconGuardMegakernel {
        /// JSON input source (`"-"` for `stdin` or path).
        input: String,
    },
    /// Advance the post-Von-Neumann `EdgeSiliconGovernor` enforcing decode/prefill clocks, FCLK, EPP, and `SCHED_FIFO` (ADR 0041).
    SiliconGovernEdge {
        /// JSON input source (`"-"` for `stdin` or path).
        input: String,
    },
    /// Guard single-channel DRAM `LAR + RCL` co-execution with valid `LSF` and `COWS` (ADR 0042).
    SiliconGuardInterference {
        /// JSON input source (`"-"` for `stdin` or path).
        input: String,
    },
    /// Admit a private encrypted mesh or loopback serving endpoint and idle-park readiness (ADR 0043).
    SiliconAdmitMeshEndpoint {
        /// JSON input source (`"-"` for `stdin` or path).
        input: String,
    },
    /// Admit a Moiric candidate promotion and public-internet Realms custody observation (ADR 0044).
    SiliconAdmitRatchetPromotion {
        /// JSON input source (`"-"` for `stdin` or path).
        input: String,
    },
    /// Admit a whole-machine `g15-01` L3/UMC/L2/homeostasis execution lease.
    SiliconCheckWholeMachineLease {
        /// JSON input source (`"-"` for `stdin` or path).
        input: String,
    },
    /// Validate and plan a Google Cloud iterable `FabricO11y` observability store and `Spindle` enrollment.
    ObservabilityPlanStore {
        /// JSON input source (`"-"` for `stdin` or path).
        input: String,
    },
    /// Evaluate fail-closed `CanonicalEvidenceBarrier` experiment claim checkability.
    ObservabilityVerifyBarrier {
        /// JSON input source (`"-"` for `stdin` or path).
        input: String,
    },
    /// Chunk, scrub, and ingest JSON receipts into a live `Spindle` socket via `fabric-adapter`.
    ObservabilityIngestSpindle {
        /// JSON input source (`"-"` for `stdin` or path).
        input: String,
    },
    /// Query live cloud `FabricO11y` frontiers/gaps and gate on `CanonicalEvidenceBarrier`.
    ObservabilityVerifyLive {
        /// JSON input source (`"-"` for `stdin` or path).
        input: String,
    },
}

fn require_input(io: &IoOptions, usage: &str) -> Result<String, CliError> {
    io.input
        .clone()
        .ok_or_else(|| CliError::Usage(format!("{usage} requires --input <path|->")))
}

fn parse_io_only(args: &[String], usage: &str) -> Result<IoOptions, CliError> {
    let mut io = IoOptions::default();
    let mut format = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--input" => set_once(
                &mut io.input,
                take_flag_value(args, &mut i, "--input")?,
                "--input",
            )?,
            "--output" => set_once(
                &mut io.output,
                take_flag_value(args, &mut i, "--output")?,
                "--output",
            )?,
            "--format" => set_once(
                &mut format,
                parse_format(&take_flag_value(args, &mut i, "--format")?)?,
                "--format",
            )?,
            other => {
                return Err(CliError::Usage(format!(
                    "unknown flag `{other}` for {usage}"
                )));
            }
        }
        i += 1;
    }
    io.format = format.unwrap_or_default();
    Ok(io)
}

/// Parses `nomos-ctl capabilities` arguments.
///
/// Complexity: $O(\lvert A \rvert)$ time and auxiliary space in argument count $\lvert A \rvert$.
pub fn parse_capabilities_args(
    args: &[String],
) -> Result<(CapabilityCommand, IoOptions), CliError> {
    let io = parse_io_only(args, "capabilities")?;
    if io.input.is_some() {
        return Err(CliError::Usage(
            "capabilities does not accept --input".to_owned(),
        ));
    }
    Ok((CapabilityCommand::Capabilities, io))
}

/// Parses `nomos-ctl <capability-group> <action> ...` arguments.
///
/// Complexity: $O(\lvert A \rvert)$ time and auxiliary space in argument count $\lvert A \rvert$.
pub fn parse_capability_subcommand(
    group: &str,
    args: &[String],
) -> Result<(CapabilityCommand, IoOptions), CliError> {
    let Some(action) = args.first().map(String::as_str) else {
        return Err(CliError::Usage(format!(
            "missing action for `{group}` subcommand"
        )));
    };
    let rest = &args[1..];
    match (group, action) {
        ("machine", "step") => {
            let io = parse_io_only(rest, "machine step")?;
            let input = require_input(&io, "machine step")?;
            Ok((CapabilityCommand::MachineStep { input }, io))
        }
        ("clock", "compare") => {
            let io = parse_io_only(rest, "clock compare")?;
            let input = require_input(&io, "clock compare")?;
            Ok((CapabilityCommand::ClockCompare { input }, io))
        }
        ("lease", "check") => {
            let io = parse_io_only(rest, "lease check")?;
            let input = require_input(&io, "lease check")?;
            Ok((CapabilityCommand::LeaseCheck { input }, io))
        }
        ("budget", "admit") => {
            let io = parse_io_only(rest, "budget admit")?;
            let input = require_input(&io, "budget admit")?;
            Ok((CapabilityCommand::BudgetAdmit { input }, io))
        }
        ("retry", "decide") => {
            let io = parse_io_only(rest, "retry decide")?;
            let input = require_input(&io, "retry decide")?;
            Ok((CapabilityCommand::RetryDecide { input }, io))
        }
        ("request-id", "derive") => parse_request_id_derive_args(rest),
        ("nix", "parse-store-path") => parse_nix_store_path_args(rest),
        ("dataplane", "assess-fs") => {
            let io = parse_io_only(rest, "dataplane assess-fs")?;
            let input = require_input(&io, "dataplane assess-fs")?;
            Ok((CapabilityCommand::DataplaneAssessFs { input }, io))
        }
        ("dataplane", "validate-gguf") => {
            let io = parse_io_only(rest, "dataplane validate-gguf")?;
            let input = require_input(&io, "dataplane validate-gguf")?;
            Ok((CapabilityCommand::DataplaneValidateGguf { input }, io))
        }
        ("dataplane", "admit-three-pipe") => {
            let io = parse_io_only(rest, "dataplane admit-three-pipe")?;
            let input = require_input(&io, "dataplane admit-three-pipe")?;
            Ok((CapabilityCommand::DataplaneAdmitThreePipe { input }, io))
        }
        ("seam", "plan") => {
            let io = parse_io_only(rest, "seam plan")?;
            let input = require_input(&io, "seam plan")?;
            Ok((CapabilityCommand::SeamPlan { input }, io))
        }
        ("halda", "plan-three-tier") => {
            let io = parse_io_only(rest, "halda plan-three-tier")?;
            let input = require_input(&io, "halda plan-three-tier")?;
            Ok((CapabilityCommand::HaldaPlanThreeTier { input }, io))
        }
        ("halda", "plan") => {
            let io = parse_io_only(rest, "halda plan")?;
            let input = require_input(&io, "halda plan")?;
            Ok((CapabilityCommand::HaldaPlan { input }, io))
        }
        ("halda", "admit-cold-slab") => {
            let io = parse_io_only(rest, "halda admit-cold-slab")?;
            let input = require_input(&io, "halda admit-cold-slab")?;
            Ok((CapabilityCommand::HaldaAdmitColdSlab { input }, io))
        }
        ("silicon", "preflight") => {
            let io = parse_io_only(rest, "silicon preflight")?;
            let input = require_input(&io, "silicon preflight")?;
            Ok((CapabilityCommand::SiliconPreflight { input }, io))
        }
        ("silicon", "govern") => {
            let io = parse_io_only(rest, "silicon govern")?;
            let input = require_input(&io, "silicon govern")?;
            Ok((CapabilityCommand::SiliconGovern { input }, io))
        }
        ("silicon", "guard-megakernel") => {
            let io = parse_io_only(rest, "silicon guard-megakernel")?;
            let input = require_input(&io, "silicon guard-megakernel")?;
            Ok((CapabilityCommand::SiliconGuardMegakernel { input }, io))
        }
        ("silicon", "govern-edge") => {
            let io = parse_io_only(rest, "silicon govern-edge")?;
            let input = require_input(&io, "silicon govern-edge")?;
            Ok((CapabilityCommand::SiliconGovernEdge { input }, io))
        }
        ("silicon", "guard-interference") => {
            let io = parse_io_only(rest, "silicon guard-interference")?;
            let input = require_input(&io, "silicon guard-interference")?;
            Ok((CapabilityCommand::SiliconGuardInterference { input }, io))
        }
        ("silicon", "admit-mesh-endpoint") => {
            let io = parse_io_only(rest, "silicon admit-mesh-endpoint")?;
            let input = require_input(&io, "silicon admit-mesh-endpoint")?;
            Ok((CapabilityCommand::SiliconAdmitMeshEndpoint { input }, io))
        }
        ("silicon", "admit-ratchet-promotion") => {
            let io = parse_io_only(rest, "silicon admit-ratchet-promotion")?;
            let input = require_input(&io, "silicon admit-ratchet-promotion")?;
            Ok((
                CapabilityCommand::SiliconAdmitRatchetPromotion { input },
                io,
            ))
        }
        ("silicon", "check-whole-machine-lease") => {
            let io = parse_io_only(rest, "silicon check-whole-machine-lease")?;
            let input = require_input(&io, "silicon check-whole-machine-lease")?;
            Ok((
                CapabilityCommand::SiliconCheckWholeMachineLease { input },
                io,
            ))
        }
        ("observability", "plan-store") => {
            let io = parse_io_only(rest, "observability plan-store")?;
            let input = require_input(&io, "observability plan-store")?;
            Ok((CapabilityCommand::ObservabilityPlanStore { input }, io))
        }
        ("observability", "verify-barrier") => {
            let io = parse_io_only(rest, "observability verify-barrier")?;
            let input = require_input(&io, "observability verify-barrier")?;
            Ok((CapabilityCommand::ObservabilityVerifyBarrier { input }, io))
        }
        ("observability", "ingest-spindle") => {
            let io = parse_io_only(rest, "observability ingest-spindle")?;
            let input = require_input(&io, "observability ingest-spindle")?;
            Ok((CapabilityCommand::ObservabilityIngestSpindle { input }, io))
        }
        ("observability", "verify-live") => {
            let io = parse_io_only(rest, "observability verify-live")?;
            let input = require_input(&io, "observability verify-live")?;
            Ok((CapabilityCommand::ObservabilityVerifyLive { input }, io))
        }
        _ => Err(CliError::Usage(format!(
            "unknown subcommand `{group} {action}`"
        ))),
    }
}

fn parse_request_id_derive_args(
    args: &[String],
) -> Result<(CapabilityCommand, IoOptions), CliError> {
    let mut seed_hex = None;
    let mut io = IoOptions::default();
    let mut format = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--seed-hex" => set_once(
                &mut seed_hex,
                take_flag_value(args, &mut i, "--seed-hex")?,
                "--seed-hex",
            )?,
            "--input" => set_once(
                &mut io.input,
                take_flag_value(args, &mut i, "--input")?,
                "--input",
            )?,
            "--output" => set_once(
                &mut io.output,
                take_flag_value(args, &mut i, "--output")?,
                "--output",
            )?,
            "--format" => set_once(
                &mut format,
                parse_format(&take_flag_value(args, &mut i, "--format")?)?,
                "--format",
            )?,
            other => {
                return Err(CliError::Usage(format!(
                    "unknown flag `{other}` for request-id derive"
                )));
            }
        }
        i += 1;
    }
    io.format = format.unwrap_or_default();
    match (&seed_hex, &io.input) {
        (Some(_), Some(_)) => {
            return Err(CliError::Usage(
                "request-id derive accepts either --seed-hex or --input, not both".to_owned(),
            ));
        }
        (None, None) => {
            return Err(CliError::Usage(
                "request-id derive requires --seed-hex <64-hex> or --input <path|->".to_owned(),
            ));
        }
        _ => {}
    }
    let input = io.input.clone();
    Ok((CapabilityCommand::RequestIdDerive { seed_hex, input }, io))
}

fn parse_nix_store_path_args(args: &[String]) -> Result<(CapabilityCommand, IoOptions), CliError> {
    let mut path = None;
    let mut io = IoOptions::default();
    let mut format = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--path" => set_once(
                &mut path,
                take_flag_value(args, &mut i, "--path")?,
                "--path",
            )?,
            "--input" => set_once(
                &mut io.input,
                take_flag_value(args, &mut i, "--input")?,
                "--input",
            )?,
            "--output" => set_once(
                &mut io.output,
                take_flag_value(args, &mut i, "--output")?,
                "--output",
            )?,
            "--format" => set_once(
                &mut format,
                parse_format(&take_flag_value(args, &mut i, "--format")?)?,
                "--format",
            )?,
            other => {
                return Err(CliError::Usage(format!(
                    "unknown flag `{other}` for nix parse-store-path"
                )));
            }
        }
        i += 1;
    }
    io.format = format.unwrap_or_default();
    match (&path, &io.input) {
        (Some(_), Some(_)) => {
            return Err(CliError::Usage(
                "nix parse-store-path accepts either --path or --input, not both".to_owned(),
            ));
        }
        (None, None) => {
            return Err(CliError::Usage(
                "nix parse-store-path requires --path <store-path> or --input <path|->".to_owned(),
            ));
        }
        _ => {}
    }
    let input = io.input.clone();
    Ok((CapabilityCommand::NixParseStorePath { path, input }, io))
}

fn req_u64(obj: &Value, key: &str) -> Result<u64, CliError> {
    obj.get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| CliError::Usage(format!("missing or invalid integer field `{key}`")))
}

fn req_u32(obj: &Value, key: &str) -> Result<u32, CliError> {
    let raw = req_u64(obj, key)?;
    u32::try_from(raw).map_err(|_| CliError::Usage(format!("field `{key}` exceeds u32")))
}

fn req_u16(obj: &Value, key: &str) -> Result<u16, CliError> {
    let raw = req_u64(obj, key)?;
    u16::try_from(raw).map_err(|_| CliError::Usage(format!("field `{key}` exceeds u16")))
}

pub(crate) fn req_str<'a>(obj: &'a Value, key: &str) -> Result<&'a str, CliError> {
    obj.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| CliError::Usage(format!("missing or invalid string field `{key}`")))
}

fn req_bool(obj: &Value, key: &str) -> Result<bool, CliError> {
    obj.get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| CliError::Usage(format!("missing or invalid boolean field `{key}`")))
}

pub(crate) fn expect_json_object<'a>(
    val: &'a Value,
    label: &str,
) -> Result<&'a serde_json::Map<String, Value>, CliError> {
    val.as_object()
        .ok_or_else(|| CliError::Usage(format!("{label} must be a JSON object")))
}

pub(crate) fn reject_unknown_keys(
    obj: &serde_json::Map<String, Value>,
    allowed: &[&str],
    label: &str,
) -> Result<(), CliError> {
    for key in obj.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(CliError::Usage(format!("unknown field `{key}` in {label}")));
        }
    }
    Ok(())
}

fn opt_u64_default(obj: &Value, key: &str, default: u64) -> Result<u64, CliError> {
    match obj.get(key) {
        None => Ok(default),
        Some(v) => v
            .as_u64()
            .ok_or_else(|| CliError::Usage(format!("invalid integer field `{key}`"))),
    }
}

fn opt_nullable_u64(obj: &Value, key: &str) -> Result<Option<u64>, CliError> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .map(Some)
            .ok_or_else(|| CliError::Usage(format!("invalid integer field `{key}`"))),
    }
}

fn opt_nullable_i64(obj: &Value, key: &str) -> Result<Option<i64>, CliError> {
    match obj.get(key) {
        None => Ok(None),
        Some(v) => v
            .as_i64()
            .map(Some)
            .ok_or_else(|| CliError::Usage(format!("invalid signed integer field `{key}`"))),
    }
}

fn opt_u64_no_null(obj: &Value, key: &str) -> Result<Option<u64>, CliError> {
    match obj.get(key) {
        None => Ok(None),
        Some(v) => v
            .as_u64()
            .map(Some)
            .ok_or_else(|| CliError::Usage(format!("invalid integer field `{key}`"))),
    }
}

fn opt_u32_no_null(obj: &Value, key: &str) -> Result<Option<u32>, CliError> {
    match opt_u64_no_null(obj, key)? {
        None => Ok(None),
        Some(raw) => u32::try_from(raw)
            .map(Some)
            .map_err(|_| CliError::Usage(format!("field `{key}` exceeds u32"))),
    }
}

fn opt_bool_no_null(obj: &Value, key: &str) -> Result<Option<bool>, CliError> {
    match obj.get(key) {
        None => Ok(None),
        Some(v) => v
            .as_bool()
            .map(Some)
            .ok_or_else(|| CliError::Usage(format!("invalid bool field `{key}`"))),
    }
}

fn opt_u32_default(obj: &Value, key: &str, default: u32) -> Result<u32, CliError> {
    match obj.get(key) {
        None => Ok(default),
        Some(v) => {
            let raw = v
                .as_u64()
                .ok_or_else(|| CliError::Usage(format!("invalid integer field `{key}`")))?;
            u32::try_from(raw).map_err(|_| CliError::Usage(format!("field `{key}` exceeds u32")))
        }
    }
}

pub(crate) fn opt_u16_default(obj: &Value, key: &str, default: u16) -> Result<u16, CliError> {
    match obj.get(key) {
        None => Ok(default),
        Some(v) => {
            let raw = v
                .as_u64()
                .ok_or_else(|| CliError::Usage(format!("invalid integer field `{key}`")))?;
            u16::try_from(raw).map_err(|_| CliError::Usage(format!("field `{key}` exceeds u16")))
        }
    }
}

fn opt_u8_default(obj: &Value, key: &str, default: u8) -> Result<u8, CliError> {
    match obj.get(key) {
        None => Ok(default),
        Some(v) => {
            let raw = v
                .as_u64()
                .ok_or_else(|| CliError::Usage(format!("invalid integer field `{key}`")))?;
            u8::try_from(raw).map_err(|_| CliError::Usage(format!("field `{key}` exceeds u8")))
        }
    }
}

fn opt_bool_default(obj: &Value, key: &str, default: bool) -> Result<bool, CliError> {
    match obj.get(key) {
        None => Ok(default),
        Some(v) => v
            .as_bool()
            .ok_or_else(|| CliError::Usage(format!("invalid boolean field `{key}`"))),
    }
}

pub(crate) fn opt_str_no_null<'a>(obj: &'a Value, key: &str) -> Result<Option<&'a str>, CliError> {
    match obj.get(key) {
        None => Ok(None),
        Some(v) => v
            .as_str()
            .map(Some)
            .ok_or_else(|| CliError::Usage(format!("invalid string field `{key}`"))),
    }
}

fn opt_nullable_u32(obj: &Value, key: &str) -> Result<Option<u32>, CliError> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let raw = v
                .as_u64()
                .ok_or_else(|| CliError::Usage(format!("invalid integer field `{key}`")))?;
            u32::try_from(raw)
                .map(Some)
                .map_err(|_| CliError::Usage(format!("field `{key}` exceeds u32")))
        }
    }
}

fn opt_nullable_u8(obj: &Value, key: &str) -> Result<Option<u8>, CliError> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let raw = v
                .as_u64()
                .ok_or_else(|| CliError::Usage(format!("invalid integer field `{key}`")))?;
            u8::try_from(raw)
                .map(Some)
                .map_err(|_| CliError::Usage(format!("field `{key}` exceeds u8")))
        }
    }
}

fn opt_nullable_str<'a>(obj: &'a Value, key: &str) -> Result<Option<&'a str>, CliError> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_str()
            .map(Some)
            .ok_or_else(|| CliError::Usage(format!("invalid string field `{key}`"))),
    }
}

fn opt_nullable_bool(obj: &Value, key: &str) -> Result<Option<bool>, CliError> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_bool()
            .map(Some)
            .ok_or_else(|| CliError::Usage(format!("invalid boolean field `{key}`"))),
    }
}

fn opt_nullable_credential_mode_octal(obj: &Value, key: &str) -> Result<Option<u16>, CliError> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => {
            let raw = n
                .as_u64()
                .ok_or_else(|| CliError::Usage(format!("invalid octal mode `{key}`")))?;
            if raw > 0o7777 {
                return Err(CliError::Usage(format!(
                    "field `{key}` exceeds 0o7777 POSIX mode bits"
                )));
            }
            let mode = u16::try_from(raw)
                .map_err(|_| CliError::Usage(format!("field `{key}` exceeds u16")))?;
            Ok(Some(mode))
        }
        Some(Value::String(s)) => {
            if !(3..=4).contains(&s.len()) || !s.bytes().all(|b| (b'0'..=b'7').contains(&b)) {
                return Err(CliError::Usage(format!(
                    "invalid octal mode string `{s}` for `{key}`"
                )));
            }
            let parsed = u16::from_str_radix(s, 8)
                .map_err(|_| CliError::Usage(format!("invalid octal mode `{s}` for `{key}`")))?;
            Ok(Some(parsed))
        }
        Some(_) => Err(CliError::Usage(format!(
            "invalid `{key}` (expected integer, octal string, or null)"
        ))),
    }
}

fn opt_str_default<'a>(obj: &'a Value, key: &str, default: &'a str) -> Result<&'a str, CliError> {
    match obj.get(key) {
        None => Ok(default),
        Some(v) => v
            .as_str()
            .ok_or_else(|| CliError::Usage(format!("invalid string field `{key}`"))),
    }
}

fn parse_digest_field(obj: &Value, key: &str) -> Result<Digest, CliError> {
    let hex = req_str(obj, key)?;
    Digest::from_hex(hex).map_err(|_| CliError::Usage(format!("invalid 64-hex `{key}`")))
}

fn parse_clock_stamp(obj: &Value) -> Result<ClockStamp, CliError> {
    let map = expect_json_object(obj, "clock stamp")?;
    reject_unknown_keys(
        map,
        &["boot_id_hash", "boottime_ns", "wall_epoch_secs"],
        "clock stamp",
    )?;
    Ok(ClockStamp {
        boot_id_hash: parse_digest_field(obj, "boot_id_hash")?,
        boottime_ns: req_u64(obj, "boottime_ns")?,
        wall_epoch_secs: req_u64(obj, "wall_epoch_secs")?,
    })
}

fn capabilities_manifest_json() -> Value {
    json!({
        "capabilities": [
            {
                "id": "budget-admission",
                "owner": "nomos-core::offload::budget",
                "layer": "core",
                "api_surface": "nomos-app::capabilities::evaluate_budget_admission",
                "cli_command": "nomos-ctl budget",
                "complexity": "O(1) time, O(1) space"
            },
            {
                "id": "clock-stamp",
                "owner": "nomos-core::time::ClockStamp",
                "layer": "core",
                "api_surface": "nomos-app::capabilities::compare_clock_stamps",
                "cli_command": "nomos-ctl clock compare",
                "complexity": "O(1) time, O(1) space"
            },
            {
                "id": "cold-slab-admission",
                "owner": "nomos-core::dataplane::halda::ColdSlabAdmission",
                "layer": "core",
                "api_surface": "nomos-app::capabilities::evaluate_cold_slab_admission",
                "cli_command": "nomos-ctl halda admit-cold-slab",
                "complexity": "O(1) time, O(1) space"
            },
            {
                "id": "edge-silicon-governor",
                "owner": "nomos-core::governor::silicon::EdgeSiliconGovernor",
                "layer": "core",
                "api_surface": "nomos-app::capabilities::advance_edge_silicon_governor",
                "cli_command": "nomos-ctl silicon govern-edge",
                "complexity": "O(|e|) time in EPP string length, O(1) space"
            },
            {
                "id": "halda-edge-placement",
                "owner": "nomos-core::dataplane::halda",
                "layer": "core",
                "api_surface": "nomos-app::capabilities::schedule_halda_three_tier",
                "cli_command": "nomos-ctl halda plan-three-tier",
                "complexity": "O(1) 3-tier / O(L*M) edge time, O(M) stack space"
            },
            {
                "id": "inference-dataplane",
                "owner": "nomos-core::dataplane",
                "layer": "core",
                "api_surface": "nomos-app::capabilities::evaluate_dataplane_fs",
                "cli_command": "nomos-ctl dataplane assess-fs",
                "complexity": "O(1) fs / O(T) gguf time, O(1) space"
            },
            {
                "id": "lease-staleness",
                "owner": "nomos-core::lease::Lease",
                "layer": "core",
                "api_surface": "nomos-app::capabilities::assess_lease_staleness",
                "cli_command": "nomos-ctl lease check",
                "complexity": "O(1) time, O(1) space"
            },
            {
                "id": "machine-driver",
                "owner": "nomos-core::machine::Machine",
                "layer": "core",
                "api_surface": "nomos-app::capabilities::step_machine",
                "cli_command": "nomos-ctl machine step",
                "complexity": "O(1) step overhead"
            },
            {
                "id": "many-body-interference-guard",
                "owner": "nomos-core::governor::silicon::ManyBodyInterferenceGuard",
                "layer": "core",
                "api_surface": "nomos-app::capabilities::evaluate_many_body_interference",
                "cli_command": "nomos-ctl silicon guard-interference",
                "complexity": "O(1) time, O(1) space"
            },
            {
                "id": "megakernel-occupancy-guard",
                "owner": "nomos-core::governor::silicon::MegakernelOccupancyGuard",
                "layer": "core",
                "api_surface": "nomos-app::capabilities::evaluate_megakernel_occupancy",
                "cli_command": "nomos-ctl silicon guard-megakernel",
                "complexity": "O(1) time, O(1) space"
            },
            {
                "id": "mesh-endpoint-admission",
                "owner": "nomos-core::governor::silicon::MeshEndpointAdmission",
                "layer": "core",
                "api_surface": "nomos-app::capabilities::evaluate_mesh_endpoint_admission",
                "cli_command": "nomos-ctl silicon admit-mesh-endpoint",
                "complexity": "O(1) time, O(1) space"
            },
            {
                "id": "mesh-ula",
                "owner": "nomos-core::mesh::MESH_ULA_PREFIX",
                "layer": "core",
                "api_surface": "nomos-app::capabilities::derive_mesh_ula",
                "cli_command": "nomos-ctl mesh derive-ula",
                "complexity": "O(1) time, O(1) space"
            },
            {
                "id": "moiric-ratchet-and-realm-custody",
                "owner": "nomos-core::governor::silicon::MoiricRatchetAndRealmCustody",
                "layer": "core",
                "api_surface": "nomos-app::capabilities::evaluate_moiric_ratchet_custody",
                "cli_command": "nomos-ctl silicon admit-ratchet-promotion",
                "complexity": "O(1) time, O(1) space"
            },
            {
                "id": "nix-store-path",
                "owner": "nomos-core::nix::store_path::StorePathBasename",
                "layer": "core",
                "api_surface": "nomos-app::capabilities::validate_store_path",
                "cli_command": "nomos-ctl nix parse-store-path",
                "complexity": "O(n) time, O(n) space"
            },
            {
                "id": "observability-evidence-barrier",
                "owner": "nomos-core::observability_store::CanonicalEvidenceBarrier",
                "layer": "core",
                "api_surface": "nomos-app::capabilities::evaluate_observability_evidence_barrier",
                "cli_command": "nomos-ctl observability",
                "complexity": "O(M log M) store plan over M<=32 origins / O(1) barrier, O(M) space"
            },
            {
                "id": "request-id",
                "owner": "nomos-core::id::request_id",
                "layer": "core",
                "api_surface": "nomos-app::capabilities::derive_request_id",
                "cli_command": "nomos-ctl request-id derive",
                "complexity": "O(1) time, O(1) space"
            },
            {
                "id": "retry-policy",
                "owner": "nomos-core::retry::RetryPolicy",
                "layer": "core",
                "api_surface": "nomos-app::capabilities::compute_retry_delay",
                "cli_command": "nomos-ctl retry decide",
                "complexity": "O(1) time, O(1) space"
            },
            {
                "id": "silicon-governor",
                "owner": "nomos-core::governor::silicon",
                "layer": "core",
                "api_surface": "nomos-app::capabilities::evaluate_silicon_preflight",
                "cli_command": "nomos-ctl silicon preflight",
                "complexity": "O(L) preflight / O(1) govern time, O(1) space"
            },
            {
                "id": "sovereign-service-seam",
                "owner": "nomos-core::dataplane::seam",
                "layer": "core",
                "api_surface": "nomos-app::capabilities::evaluate_sovereign_seam",
                "cli_command": "nomos-ctl seam plan",
                "complexity": "O(E) time over E<=8 endpoints, O(1) space"
            },
            {
                "id": "three-pipe-expert-admission",
                "owner": "nomos-core::dataplane::moe::ThreePipeExpertPlacement",
                "layer": "core",
                "api_surface": "nomos-app::capabilities::evaluate_three_pipe_expert_admission",
                "cli_command": "nomos-ctl dataplane admit-three-pipe",
                "complexity": "O(1) time, O(1) space"
            }
        ]
    })
}

fn parse_fsm_state(raw: &str) -> Result<State, CliError> {
    match raw {
        "init" => Ok(State::Init),
        "admitted" => Ok(State::Admitted),
        "provisioning" => Ok(State::Provisioning),
        "running" => Ok(State::Running),
        "draining_cache" => Ok(State::DrainingCache),
        "teardown" => Ok(State::Teardown),
        "suspect_unreaped" => Ok(State::SuspectUnreaped),
        "verified_reaped" => Ok(State::VerifiedReaped),
        "archived" => Ok(State::Archived),
        other => Err(CliError::Usage(format!("invalid state `{other}`"))),
    }
}

fn parse_fsm_event(raw: &str) -> Result<Event, CliError> {
    match raw {
        "budget_admitted" => Ok(Event::BudgetAdmitted),
        "create_ok" => Ok(Event::CreateOk),
        "create_error_or_timeout" => Ok(Event::CreateErrorOrTimeout),
        "ssh_ready_and_key_loaded" => Ok(Event::SshReadyAndKeyLoaded),
        "provision_timeout_or_error" => Ok(Event::ProvisionTimeoutOrError),
        "job_exited" => Ok(Event::JobExited),
        "wall_timeout" => Ok(Event::WallTimeout),
        "preempted_dead_or_unreachable" => Ok(Event::PreemptedDeadOrUnreachable),
        "drain_complete" => Ok(Event::DrainComplete),
        "drain_timeout_or_lost" => Ok(Event::DrainTimeoutOrLost),
        "teardown_verified_gone" => Ok(Event::TeardownVerifiedGone),
        "reap_failed" => Ok(Event::ReapFailed),
        "reap_confirmed" => Ok(Event::ReapConfirmed),
        "ledger_reconciled" => Ok(Event::LedgerReconciled),
        "lease_expired" => Ok(Event::LeaseExpired),
        other => Err(CliError::Usage(format!("invalid event `{other}`"))),
    }
}

fn assessment_label(assessment: Assessment) -> &'static str {
    match assessment {
        Assessment::Satisfied => "satisfied",
        Assessment::Variance(Variance::Broken) => "variance:broken",
        Assessment::Variance(_) => "variance",
        Assessment::Indeterminate(Reason::CollectionFailed(_)) | Assessment::Indeterminate(_) => {
            "indeterminate"
        }
    }
}

fn halda_three_tier_error_code(err: HaldaThreeTierError) -> &'static str {
    match err {
        HaldaThreeTierError::InvalidBudget => "invalid_budget",
        HaldaThreeTierError::InvalidWorkload => "invalid_workload",
        HaldaThreeTierError::UnalignedNvmeSlab => "unaligned_nvme_slab",
        HaldaThreeTierError::EngramNotTier2Only { .. } => "engram_not_tier2_only",
        HaldaThreeTierError::Tier0VramExceeded { .. } => "tier0_vram_exceeded",
        HaldaThreeTierError::Tier1RamExceeded { .. } => "tier1_ram_exceeded",
        HaldaThreeTierError::Tier2NvmeExceeded { .. } => "tier2_nvme_exceeded",
        HaldaThreeTierError::EngramPrefetchExceedsComputeWindow { .. } => {
            "engram_prefetch_exceeds_compute_window"
        }
        HaldaThreeTierError::ArithmeticOverflow => "arithmetic_overflow",
    }
}

fn execute_halda_three_tier(payload: &Value) -> Result<(Value, u8), CliError> {
    let root = expect_json_object(payload, "halda plan-three-tier payload")?;
    let (budget, workload) = if let (Some(b), Some(w)) =
        (payload.get("budget"), payload.get("workload"))
    {
        reject_unknown_keys(
            root,
            &["budget", "workload"],
            "halda plan-three-tier payload",
        )?;
        let b_map = expect_json_object(b, "budget")?;
        reject_unknown_keys(
            b_map,
            &[
                "t0_vram_budget_bytes",
                "t1_ram_budget_bytes",
                "t1_os_headroom_bytes",
                "t2_nvme_budget_bytes",
                "nvme_odirect_mib_per_s",
                "nvme_base_latency_us",
                "layer0_1_gpu_compute_us",
            ],
            "budget",
        )?;
        let w_map = expect_json_object(w, "workload")?;
        reject_unknown_keys(
            w_map,
            &[
                "t0_trunk_and_attention_bytes",
                "t0_mtp_head_bytes",
                "t0_hot_experts_bytes",
                "t1_expert_pool_bytes",
                "t1_expert_count",
                "t2_engram_slab_bytes",
                "t2_cold_experts_bytes",
                "engram_vram_bytes",
                "engram_ram_bytes",
                "engram_step0_read_bytes",
            ],
            "workload",
        )?;
        let budget = HaldaThreeTierBudget {
            t0_vram_budget_bytes: req_u64(b, "t0_vram_budget_bytes")?,
            t1_ram_budget_bytes: req_u64(b, "t1_ram_budget_bytes")?,
            t1_os_headroom_bytes: req_u64(b, "t1_os_headroom_bytes")?,
            t2_nvme_budget_bytes: req_u64(b, "t2_nvme_budget_bytes")?,
            nvme_odirect_mib_per_s: req_u32(b, "nvme_odirect_mib_per_s")?,
            nvme_base_latency_us: req_u32(b, "nvme_base_latency_us")?,
            layer0_1_gpu_compute_us: req_u32(b, "layer0_1_gpu_compute_us")?,
        };
        let workload = HaldaThreeTierWorkload {
            t0_trunk_and_attention_bytes: req_u64(w, "t0_trunk_and_attention_bytes")?,
            t0_mtp_head_bytes: opt_u64_default(w, "t0_mtp_head_bytes", 0)?,
            t0_hot_experts_bytes: opt_u64_default(w, "t0_hot_experts_bytes", 0)?,
            t1_expert_pool_bytes: req_u64(w, "t1_expert_pool_bytes")?,
            t1_expert_count: req_u32(w, "t1_expert_count")?,
            t2_engram_slab_bytes: req_u64(w, "t2_engram_slab_bytes")?,
            t2_cold_experts_bytes: opt_u64_default(w, "t2_cold_experts_bytes", 0)?,
            engram_vram_bytes: opt_u64_default(w, "engram_vram_bytes", 0)?,
            engram_ram_bytes: opt_u64_default(w, "engram_ram_bytes", 0)?,
            engram_step0_read_bytes: req_u64(w, "engram_step0_read_bytes")?,
        };
        (budget, workload)
    } else if let (Some(tb), Some(tp)) = (payload.get("tier_budget"), payload.get("tier_placement"))
    {
        reject_unknown_keys(
            root,
            &[
                "ok",
                "tier_budget",
                "tier_placement",
                "nvme_odirect_mib_per_s",
                "nvme_base_latency_us",
                "layer0_1_gpu_compute_us",
                "engram_step0_read_bytes",
            ],
            "Signet tier_budget payload",
        )?;
        let tb_map = expect_json_object(tb, "tier_budget")?;
        reject_unknown_keys(
            tb_map,
            &[
                "t0_vram_budget_bytes",
                "t1_host_total_avail_bytes",
                "t1_ram_budget_bytes",
                "t1_min_headroom_bytes",
                "t1_os_headroom_bytes",
                "t2_nvme_budget_bytes",
            ],
            "tier_budget",
        )?;
        let tp_map = expect_json_object(tp, "tier_placement")?;
        reject_unknown_keys(
            tp_map,
            &[
                "backbone_and_kv_t0_bytes",
                "mtp_head_t0_bytes",
                "hot_experts_t0_bytes",
                "warm_experts_t1_bytes",
                "warm_experts_t1_count",
                "engram_t2_slab_bytes",
                "cold_experts_t2_bytes",
                "engram_t0_vram_bytes",
                "engram_t1_cache_bytes",
            ],
            "tier_placement",
        )?;
        let t1_ram_budget_bytes = match (
            tb.get("t1_host_total_avail_bytes"),
            tb.get("t1_ram_budget_bytes"),
        ) {
            (Some(_), Some(_)) => {
                return Err(CliError::Usage(
                    "specify at most one of `t1_host_total_avail_bytes` or `t1_ram_budget_bytes`"
                        .to_owned(),
                ));
            }
            (Some(v), None) | (None, Some(v)) => v.as_u64().ok_or_else(|| {
                CliError::Usage("invalid tier_budget.t1_host_total_avail_bytes".to_owned())
            })?,
            (None, None) => {
                return Err(CliError::Usage(
                    "missing tier_budget.t1_host_total_avail_bytes".to_owned(),
                ));
            }
        };
        let t1_os_headroom_bytes = match (
            tb.get("t1_min_headroom_bytes"),
            tb.get("t1_os_headroom_bytes"),
        ) {
            (Some(_), Some(_)) => {
                return Err(CliError::Usage(
                    "specify at most one of `t1_min_headroom_bytes` or `t1_os_headroom_bytes`"
                        .to_owned(),
                ));
            }
            (Some(v), None) | (None, Some(v)) => v.as_u64().ok_or_else(|| {
                CliError::Usage("invalid tier_budget.t1_min_headroom_bytes".to_owned())
            })?,
            (None, None) => 0,
        };
        let budget = HaldaThreeTierBudget {
            t0_vram_budget_bytes: req_u64(tb, "t0_vram_budget_bytes")?,
            t1_ram_budget_bytes,
            t1_os_headroom_bytes,
            t2_nvme_budget_bytes: req_u64(tb, "t2_nvme_budget_bytes")?,
            nvme_odirect_mib_per_s: opt_u32_default(
                payload,
                "nvme_odirect_mib_per_s",
                G15_NVME_ODIRECT_MIB_PER_S,
            )?,
            nvme_base_latency_us: opt_u32_default(payload, "nvme_base_latency_us", 120)?,
            layer0_1_gpu_compute_us: opt_u32_default(payload, "layer0_1_gpu_compute_us", 2_500)?,
        };
        let workload = HaldaThreeTierWorkload {
            t0_trunk_and_attention_bytes: req_u64(tp, "backbone_and_kv_t0_bytes")?,
            t0_mtp_head_bytes: opt_u64_default(tp, "mtp_head_t0_bytes", 0)?,
            t0_hot_experts_bytes: opt_u64_default(tp, "hot_experts_t0_bytes", 0)?,
            t1_expert_pool_bytes: req_u64(tp, "warm_experts_t1_bytes")?,
            t1_expert_count: req_u32(tp, "warm_experts_t1_count")?,
            t2_engram_slab_bytes: req_u64(tp, "engram_t2_slab_bytes")?,
            t2_cold_experts_bytes: opt_u64_default(tp, "cold_experts_t2_bytes", 0)?,
            engram_vram_bytes: opt_u64_default(tp, "engram_t0_vram_bytes", 0)?,
            engram_ram_bytes: opt_u64_default(tp, "engram_t1_cache_bytes", 0)?,
            engram_step0_read_bytes: opt_u64_default(
                payload,
                "engram_step0_read_bytes",
                2 * HALDA_MIB_BYTES,
            )?,
        };
        (budget, workload)
    } else if payload.get("num_hidden_layers").is_some() && payload.get("num_experts").is_some() {
        reject_unknown_keys(
            root,
            &[
                "ok",
                "adapter",
                "model_family",
                "num_hidden_layers",
                "num_experts",
                "experts_per_tok",
                "phrase_slab_layers",
                "mtp_depth",
                "has_engram",
                "three_pipe_split",
            ],
            "signet topology emit payload",
        )?;
        // Direct pipe from `signet topology emit --adapter <...> --format json`.
        let num_layers = req_u64(payload, "num_hidden_layers")?;
        let num_experts = req_u32(payload, "num_experts")?;
        let phrase_layers = match payload.get("phrase_slab_layers") {
            None => 1u64,
            Some(Value::Array(arr)) => arr.len().max(1) as u64,
            Some(_) => {
                return Err(CliError::Usage(
                    "invalid `phrase_slab_layers` (expected array)".to_owned(),
                ));
            }
        };
        let budget = HaldaThreeTierBudget {
            t0_vram_budget_bytes: G15_VRAM_BUDGET_BYTES,
            t1_ram_budget_bytes: G15_USABLE_RAM_BYTES,
            t1_os_headroom_bytes: 1_536 * HALDA_MIB_BYTES,
            t2_nvme_budget_bytes: 64 * 1_024 * HALDA_MIB_BYTES,
            nvme_odirect_mib_per_s: G15_NVME_ODIRECT_MIB_PER_S,
            nvme_base_latency_us: 120,
            layer0_1_gpu_compute_us: 2_500,
        };
        let t0_trunk = (num_layers.saturating_mul(60) * HALDA_MIB_BYTES)
            .clamp(HALDA_ENGRAM_PAGE_BYTES, 2_400 * HALDA_MIB_BYTES);
        let t1_pool = if num_experts > 0 {
            (u64::from(num_experts).saturating_mul(16) * HALDA_MIB_BYTES)
                .min(4_096 * HALDA_MIB_BYTES)
        } else {
            0
        };
        let workload = HaldaThreeTierWorkload {
            t0_trunk_and_attention_bytes: t0_trunk,
            t0_mtp_head_bytes: 256 * HALDA_MIB_BYTES,
            t0_hot_experts_bytes: 512 * HALDA_MIB_BYTES,
            t1_expert_pool_bytes: t1_pool,
            t1_expert_count: num_experts,
            t2_engram_slab_bytes: phrase_layers
                .saturating_mul(2_048)
                .saturating_mul(HALDA_MIB_BYTES),
            t2_cold_experts_bytes: 2_048 * HALDA_MIB_BYTES,
            engram_vram_bytes: 0,
            engram_ram_bytes: 0,
            engram_step0_read_bytes: 2 * HALDA_MIB_BYTES,
        };
        (budget, workload)
    } else {
        return Err(CliError::Usage(
            "halda plan-three-tier expects `{budget, workload}`, Signet `{tier_budget, tier_placement}`, or `signet topology emit` JSON"
                .to_owned(),
        ));
    };

    match schedule_halda_three_tier(budget, workload) {
        Ok(plan) => Ok((
            json!({
                "ok": true,
                "t0_vram_used_bytes": plan.t0_vram_used_bytes,
                "t0_vram_free_bytes": plan.t0_vram_free_bytes,
                "t1_ram_used_bytes": plan.t1_ram_used_bytes,
                "t1_ram_headroom_bytes": plan.t1_ram_headroom_bytes,
                "t1_expert_count": plan.t1_expert_count,
                "t2_nvme_used_bytes": plan.t2_nvme_used_bytes,
                "t2_nvme_free_bytes": plan.t2_nvme_free_bytes,
                "engram_vram_bytes": plan.engram_vram_bytes,
                "engram_ram_bytes": plan.engram_ram_bytes,
                "step0_engram_prefetch_us": plan.step0_engram_prefetch_us,
                "prefetch_slack_us": plan.prefetch_slack_us,
            }),
            0,
        )),
        Err(err) => Ok((
            json!({
                "ok": false,
                "error_code": halda_three_tier_error_code(err),
                "error": err.to_string(),
            }),
            3,
        )),
    }
}

fn execute_halda_edge(payload: &Value) -> Result<(Value, u8), CliError> {
    let root = expect_json_object(payload, "halda plan payload")?;
    reject_unknown_keys(
        root,
        &["max_stage_rtt_us", "nodes", "layers"],
        "halda plan payload",
    )?;
    let max_stage_rtt_us = req_u32(payload, "max_stage_rtt_us")?;
    let raw_nodes = payload
        .get("nodes")
        .and_then(Value::as_array)
        .ok_or_else(|| CliError::Usage("missing `nodes` array".to_owned()))?;
    let raw_layers = payload
        .get("layers")
        .and_then(Value::as_array)
        .ok_or_else(|| CliError::Usage("missing `layers` array".to_owned()))?;

    let mut nodes = Vec::with_capacity(raw_nodes.len());
    for n in raw_nodes {
        let n_map = expect_json_object(n, "node")?;
        reject_unknown_keys(
            n_map,
            &[
                "node_id",
                "ram_budget_bytes",
                "link_kind",
                "rtt_us",
                "bandwidth_mb_per_s",
                "psi_some_bps",
                "psi_yield_threshold_bps",
                "compute_us_per_mib",
            ],
            "node",
        )?;
        let link_kind = match req_str(n, "link_kind")? {
            "local_pcie" => HaldaLinkKind::LocalPcie,
            "lan_25gbe" => HaldaLinkKind::Lan25GbE,
            "wireguard_overlay" => HaldaLinkKind::WireGuardOverlay,
            other => return Err(CliError::Usage(format!("invalid link_kind `{other}`"))),
        };
        nodes.push(HaldaNodeSpec {
            node_id: req_u16(n, "node_id")?,
            ram_budget_bytes: req_u64(n, "ram_budget_bytes")?,
            link_kind,
            rtt_us: req_u32(n, "rtt_us")?,
            bandwidth_mb_per_s: req_u32(n, "bandwidth_mb_per_s")?,
            psi_some_bps: req_u16(n, "psi_some_bps")?,
            psi_yield_threshold_bps: req_u16(n, "psi_yield_threshold_bps")?,
            compute_us_per_mib: req_u32(n, "compute_us_per_mib")?,
        });
    }

    let mut layers = Vec::with_capacity(raw_layers.len());
    for l in raw_layers {
        let l_map = expect_json_object(l, "layer")?;
        reject_unknown_keys(
            l_map,
            &["layer_idx", "weight_bytes", "activation_bytes"],
            "layer",
        )?;
        layers.push(HaldaLayerSpec {
            layer_idx: req_u16(l, "layer_idx")?,
            weight_bytes: req_u64(l, "weight_bytes")?,
            activation_bytes: req_u32(l, "activation_bytes")?,
        });
    }

    match schedule_halda_edge(&nodes, &layers, HaldaPlacementConfig { max_stage_rtt_us }) {
        Ok(plan) => {
            let allocs: Vec<Value> = plan
                .active_allocations()
                .iter()
                .map(|a| {
                    json!({
                        "node_id": a.node_id,
                        "layer_count": a.layer_count,
                        "assigned_bytes": a.assigned_bytes,
                        "estimated_cost_us": a.estimated_cost_us,
                        "psi_yielded": a.psi_yielded,
                        "rtt_excluded": a.rtt_excluded,
                    })
                })
                .collect();
            Ok((
                json!({
                    "ok": true,
                    "node_count": plan.node_count,
                    "total_layers_placed": plan.total_layers_placed,
                    "total_cost_us": plan.total_cost_us,
                    "inter_node_hops": plan.inter_node_hops,
                    "psi_yielded_nodes": plan.psi_yielded_nodes,
                    "rtt_excluded_nodes": plan.rtt_excluded_nodes,
                    "allocations": allocs,
                }),
                0,
            ))
        }
        Err(err) => Ok((
            json!({
                "ok": false,
                "error": err.to_string(),
            }),
            3,
        )),
    }
}

fn req_single_gpu_selector<'a>(
    payload: &'a Value,
    root: &serde_json::Map<String, Value>,
) -> Result<&'a str, CliError> {
    let mut gpu_key: Option<&str> = None;
    for candidate in ["gpu_class", "gpu_arch", "gpu"] {
        if root.contains_key(candidate) {
            set_once(&mut gpu_key, candidate, candidate).map_err(|_| {
                CliError::Usage(
                    "specify at most one of `gpu_class`, `gpu_arch`, or `gpu`".to_owned(),
                )
            })?;
        }
    }
    let gpu_key = gpu_key
        .ok_or_else(|| CliError::Usage("missing `gpu_class`, `gpu_arch`, or `gpu`".to_owned()))?;
    req_str(payload, gpu_key)
}

fn execute_silicon_preflight(payload: &Value) -> Result<(Value, u8), CliError> {
    let root = expect_json_object(payload, "silicon preflight payload")?;
    reject_unknown_keys(
        root,
        &[
            "ok",
            "status",
            "gpu_class",
            "gpu_arch",
            "gpu",
            "requested_precision",
            "tensor_precision",
            "precision",
            "mma_shape",
            "throughput_multiplier",
            "recommended_mma_shape",
            "reason",
            "bar1_aperture_bytes",
            "bar1_bytes",
            "total_vram_bytes",
            "vram_bytes",
            "installed_physical_ram_bytes",
            "usable_os_ram_bytes",
            "max_tolerated_bios_reserved_bytes",
            "amd_pstate_epp",
        ],
        "silicon preflight payload",
    )?;
    let gpu_raw = req_single_gpu_selector(payload, root)?;
    let gpu_class = match gpu_raw {
        "geforce_ampere_sm86"
        | "sm_86"
        | "rtx3050ti"
        | "rtx-3050-ti"
        | "RTX 3050 Ti Laptop"
        | "RTX 3050 Ti Laptop GPU" => GpuComputeClass::GeForceAmpereSm86,
        "unthrottled_other" | "other" | "H100 SXM" | "A100 80GB SXM" | "B200 SXM" | "L4"
        | "h100" | "a100" | "b200" | "g4" | "l4" | "sm_80" | "sm_89" | "sm_90" | "sm_90a"
        | "sm_100" | "sm_100a" | "sm_120" => GpuComputeClass::UnthrottledOther,
        other if other.contains("3050") || other.contains("sm_86") => {
            GpuComputeClass::GeForceAmpereSm86
        }
        other => return Err(CliError::Usage(format!("invalid gpu_class `{other}`"))),
    };

    let explicit_precision = match (
        opt_str_no_null(payload, "requested_precision")?,
        opt_str_no_null(payload, "tensor_precision")?,
        opt_str_no_null(payload, "precision")?,
    ) {
        (Some(p), None, None) | (None, Some(p), None) | (None, None, Some(p)) => Some(p),
        (None, None, None) => None,
        _ => {
            return Err(CliError::Usage(
                "specify at most one of `requested_precision`, `tensor_precision`, or `precision`"
                    .to_owned(),
            ));
        }
    };
    let status_val = opt_str_no_null(payload, "status")?;
    let mma_shape_val = opt_str_no_null(payload, "mma_shape")?;

    let requested_precision = if let Some(explicit) = explicit_precision {
        match explicit {
            "fp16_accum_fp32" | "fp16-fp32" | "bf16-fp32" | "bf16_accum_fp32" => {
                TensorPrecisionMode::Fp16AccumFp32
            }
            "fp16_accum_fp16" | "fp16-fp16" => TensorPrecisionMode::Fp16AccumFp16,
            "int8_accum_int32" | "int8-int32" => TensorPrecisionMode::Int8AccumInt32,
            other => {
                return Err(CliError::Usage(format!(
                    "invalid requested_precision `{other}`"
                )));
            }
        }
    } else if matches!(status_val, Some("rerouted")) {
        TensorPrecisionMode::Fp16AccumFp32
    } else if let Some(mma_shape) = mma_shape_val {
        match mma_shape {
            "M16N8K16F32" => TensorPrecisionMode::Fp16AccumFp32,
            "M16N8K16F16" => TensorPrecisionMode::Fp16AccumFp16,
            "M16N8K32S32" => TensorPrecisionMode::Int8AccumInt32,
            other => return Err(CliError::Usage(format!("invalid mma_shape `{other}`"))),
        }
    } else {
        return Err(CliError::Usage(
            "missing `requested_precision`, `tensor_precision`, `precision`, or `mma_shape`"
                .to_owned(),
        ));
    };

    let bar1_aperture_bytes = match (
        root.contains_key("bar1_aperture_bytes"),
        root.contains_key("bar1_bytes"),
    ) {
        (true, true) => {
            return Err(CliError::Usage(
                "specify at most one of `bar1_aperture_bytes` or `bar1_bytes`".to_owned(),
            ));
        }
        (true, false) => opt_nullable_u64(payload, "bar1_aperture_bytes")?,
        (false, true) => opt_nullable_u64(payload, "bar1_bytes")?,
        (false, false) => None,
    };
    let total_vram_bytes = match (
        root.contains_key("total_vram_bytes"),
        root.contains_key("vram_bytes"),
    ) {
        (true, true) => {
            return Err(CliError::Usage(
                "specify at most one of `total_vram_bytes` or `vram_bytes`".to_owned(),
            ));
        }
        (true, false) => opt_nullable_u64(payload, "total_vram_bytes")?,
        (false, true) => opt_nullable_u64(payload, "vram_bytes")?,
        (false, false) => None,
    };
    let installed_physical_ram_bytes = opt_u64_default(
        payload,
        "installed_physical_ram_bytes",
        EXPECTED_PHYSICAL_RAM_8GIB_BYTES,
    )?;
    let usable_os_ram_bytes = opt_nullable_u64(payload, "usable_os_ram_bytes")?;
    let max_tolerated_bios_reserved_bytes = opt_u64_default(
        payload,
        "max_tolerated_bios_reserved_bytes",
        512 * HALDA_MIB_BYTES,
    )?;
    let amd_pstate_epp = opt_nullable_str(payload, "amd_pstate_epp")?;

    let report = evaluate_silicon_preflight(&HardwareLockoutObservation {
        gpu_class,
        requested_precision,
        bar1_aperture_bytes,
        total_vram_bytes,
        installed_physical_ram_bytes,
        usable_os_ram_bytes,
        max_tolerated_bios_reserved_bytes,
        amd_pstate_epp,
    });

    let rec_label = match report.recommended_precision {
        RecommendedTensorMode::KeepRequested => "keep_requested",
        RecommendedTensorMode::Int8AccumInt32OrFp16AccumFp16 => {
            "int8_accum_int32_or_fp16_accum_fp16"
        }
    };
    let exit_code = if report.admitted_for_inference { 0 } else { 3 };
    Ok((
        json!({
            "admitted_for_inference": report.admitted_for_inference,
            "assessment": assessment_label(report.assessment),
            "sm86_fp16_fp32_throttled": report.sm86_fp16_fp32_throttled,
            "recommended_precision": rec_label,
            "bar1_matches_vram": report.bar1_matches_vram,
            "bios_uma_ram_stolen": report.bios_uma_ram_stolen,
            "stolen_bios_ram_bytes": report.stolen_bios_ram_bytes,
            "amd_pstate_epp_performance": report.amd_pstate_epp_performance,
        }),
        exit_code,
    ))
}

fn execute_silicon_govern(payload: &Value) -> Result<(Value, u8), CliError> {
    let root = expect_json_object(payload, "silicon govern payload")?;
    reject_unknown_keys(
        root,
        &[
            "requested_phase",
            "smu_pm_table_version",
            "smu_clocks",
            "observed_sm_clock_mhz",
            "health_signal",
        ],
        "silicon govern payload",
    )?;
    let requested_phase = match req_str(payload, "requested_phase")? {
        "prefill" => SiliconPhase::Prefill,
        "decode_knee" => SiliconPhase::DecodeKnee,
        "hybrid_moe" => SiliconPhase::HybridMoE,
        other => {
            return Err(CliError::Usage(format!(
                "invalid requested_phase `{other}`"
            )));
        }
    };
    let smu_pm_table_version = opt_u32_default(
        payload,
        "smu_pm_table_version",
        RYZEN_SMU_PM_TABLE_VERSION_CEZANNE,
    )?;
    let smu_clocks = match payload.get("smu_clocks") {
        None | Some(Value::Null) => None,
        Some(Value::Object(c_map)) => {
            reject_unknown_keys(
                c_map,
                &["fclk_mhz", "uclk_mhz", "mclk_mhz", "socclk_mhz"],
                "smu_clocks",
            )?;
            let c = &payload["smu_clocks"];
            Some(SmuClockFrame {
                fclk_mhz: req_u32(c, "fclk_mhz")?,
                uclk_mhz: req_u32(c, "uclk_mhz")?,
                mclk_mhz: req_u32(c, "mclk_mhz")?,
                socclk_mhz: req_u32(c, "socclk_mhz")?,
            })
        }
        Some(_) => {
            return Err(CliError::Usage(
                "invalid `smu_clocks` (expected object or null)".to_owned(),
            ));
        }
    };
    let observed_sm_clock_mhz = opt_nullable_u32(payload, "observed_sm_clock_mhz")?;
    let health_signal = match opt_str_default(payload, "health_signal", "healthy")? {
        "healthy" => SiliconHealthSignal::Healthy,
        "abft_bit_flip" => SiliconHealthSignal::AbftBitFlip,
        "smid_canary_fault" => SiliconHealthSignal::SmidCanaryFault,
        "non_ecc_page_bit_rot" => SiliconHealthSignal::NonEccPageBitRot,
        "mercurial_core_stall" => SiliconHealthSignal::MercurialCoreStall,
        other => return Err(CliError::Usage(format!("invalid health_signal `{other}`"))),
    };

    let mut gov = SiliconGovernor::new(SiliconGovernorConfig::default());
    let decision = advance_silicon_governor(
        &mut gov,
        &SiliconSample {
            requested_phase,
            smu_pm_table_version,
            smu_clocks,
            observed_sm_clock_mhz,
            health_signal,
        },
    );

    let health_status = match decision.health_status {
        SiliconHealthStatus::Healthy => "healthy",
        SiliconHealthStatus::Ratcheted => "ratcheted",
        SiliconHealthStatus::Quarantined => "quarantined",
    };
    let phase_str = match decision.directive.phase {
        SiliconPhase::Prefill => "prefill",
        SiliconPhase::DecodeKnee => "decode_knee",
        SiliconPhase::HybridMoE => "hybrid_moe",
    };
    let exit_code = match decision.assessment {
        Assessment::Satisfied => 0,
        _ => 3,
    };
    Ok((
        json!({
            "assessment": assessment_label(decision.assessment),
            "health_status": health_status,
            "fault_count": decision.fault_count,
            "ratchet_steps": decision.ratchet_steps,
            "directive": {
                "phase": phase_str,
                "target_sm_clock_mhz": decision.directive.target_sm_clock_mhz,
                "target_mclk_mhz": decision.directive.target_mclk_mhz,
                "target_fclk_mhz": decision.directive.target_fclk_mhz,
                "target_stapm_mw": decision.directive.target_stapm_mw,
                "sm_clock_floor_mhz": decision.directive.sm_clock_floor_mhz,
            }
        }),
        exit_code,
    ))
}

/// Executes a parsed [`CapabilityCommand`] returning `(json_payload, exit_code)`.
///
/// Complexity: $O(B + L \cdot M)$ where $B$ is JSON input byte length and $L \cdot M$ is
/// bounded by Halda placement dimensions ($L \le 128, M \le 16$); $O(B)$ auxiliary space.
pub fn execute_capability(cmd: &CapabilityCommand) -> Result<(Value, u8), CliError> {
    match cmd {
        CapabilityCommand::Capabilities => Ok((capabilities_manifest_json(), 0)),
        CapabilityCommand::MachineStep { input } => {
            let payload = read_input_json(input)?;
            let root = expect_json_object(&payload, "machine step payload")?;
            reject_unknown_keys(
                root,
                &[
                    "state",
                    "retries",
                    "zone_index",
                    "lease",
                    "now",
                    "kind",
                    "event",
                ],
                "machine step payload",
            )?;
            let state = parse_fsm_state(req_str(&payload, "state")?)?;
            let retries = opt_u8_default(&payload, "retries", 0)?;
            let zone_index = opt_u8_default(&payload, "zone_index", 0)?;
            let lease = match payload.get("lease") {
                None | Some(Value::Null) => None,
                Some(Value::Object(l_map)) => {
                    reject_unknown_keys(
                        l_map,
                        &["boot_id_hash", "expires_boottime_ns", "expires_wall_secs"],
                        "lease",
                    )?;
                    let l = &payload["lease"];
                    Some(FsmLease {
                        boot_id_hash: req_u64(l, "boot_id_hash")?,
                        expires_boottime_ns: req_u64(l, "expires_boottime_ns")?,
                        expires_wall_secs: req_u64(l, "expires_wall_secs")?,
                    })
                }
                Some(_) => {
                    return Err(CliError::Usage(
                        "invalid `lease` (expected object or null)".to_owned(),
                    ));
                }
            };
            let now_obj = payload
                .get("now")
                .ok_or_else(|| CliError::Usage("missing `now` clock reading".to_owned()))?;
            let now_map = expect_json_object(now_obj, "now")?;
            reject_unknown_keys(
                now_map,
                &["boot_id_hash", "boottime_ns", "wall_epoch_secs"],
                "now",
            )?;
            let now = ClockReading {
                boot_id_hash: req_u64(now_obj, "boot_id_hash")?,
                boottime_ns: req_u64(now_obj, "boottime_ns")?,
                wall_epoch_secs: req_u64(now_obj, "wall_epoch_secs")?,
            };
            let fsm_input = match opt_str_default(&payload, "kind", "event")? {
                "zone_stockout" => OffloadInput::ZoneStockout { now },
                "event" => OffloadInput::Event {
                    event: parse_fsm_event(req_str(&payload, "event")?)?,
                    now,
                },
                other => return Err(CliError::Usage(format!("invalid kind `{other}`"))),
            };
            let current = OffloadState {
                state,
                retries,
                zone_index,
                lease,
            };
            let decision = step_offload_machine(&current, fsm_input);
            let effects: Vec<String> = decision.effects.iter().copied().map(effect_label).collect();
            Ok((
                json!({
                    "state": format!("{:?}", decision.state.state),
                    "zone": decision.state.zone(),
                    "retries": decision.state.retries,
                    "effects": effects,
                }),
                0,
            ))
        }
        CapabilityCommand::ClockCompare { input } => {
            let payload = read_input_json(input)?;
            let root = expect_json_object(&payload, "clock compare payload")?;
            reject_unknown_keys(
                root,
                &["earlier", "now", "deadline"],
                "clock compare payload",
            )?;
            let earlier = parse_clock_stamp(
                payload
                    .get("earlier")
                    .ok_or_else(|| CliError::Usage("missing `earlier` clock stamp".to_owned()))?,
            )?;
            let now = parse_clock_stamp(
                payload
                    .get("now")
                    .ok_or_else(|| CliError::Usage("missing `now` clock stamp".to_owned()))?,
            )?;
            let deadline = match payload.get("deadline") {
                None | Some(Value::Null) => None,
                Some(v @ Value::Object(_)) => Some(parse_clock_stamp(v)?),
                Some(_) => {
                    return Err(CliError::Usage(
                        "invalid `deadline` (expected object or null)".to_owned(),
                    ));
                }
            };
            let cmp = compare_clock_stamps(earlier, now, deadline);
            Ok((
                json!({
                    "rebooted": cmp.rebooted,
                    "elapsed_boottime_ns": cmp.elapsed_boottime_ns,
                    "deadline_expired": cmp.deadline_expired,
                }),
                0,
            ))
        }
        CapabilityCommand::LeaseCheck { input } => {
            let payload = read_input_json(input)?;
            let root = expect_json_object(&payload, "lease check payload")?;
            reject_unknown_keys(root, &["lease", "now"], "lease check payload")?;
            let l = payload
                .get("lease")
                .ok_or_else(|| CliError::Usage("missing `lease` object".to_owned()))?;
            let l_map = expect_json_object(l, "lease")?;
            reject_unknown_keys(
                l_map,
                &["id", "owner", "generation", "expires", "reserved_micro_usd"],
                "lease",
            )?;
            let lease = Lease {
                id: req_str(l, "id")?.to_owned(),
                owner: req_str(l, "owner")?.to_owned(),
                generation: req_u64(l, "generation")?,
                expires: parse_clock_stamp(
                    l.get("expires")
                        .ok_or_else(|| CliError::Usage("missing `lease.expires`".to_owned()))?,
                )?,
                reserved_micro_usd: req_u64(l, "reserved_micro_usd")?,
            };
            let now = parse_clock_stamp(
                payload
                    .get("now")
                    .ok_or_else(|| CliError::Usage("missing `now` clock stamp".to_owned()))?,
            )?;
            let outcome = assess_lease_staleness(&lease, now);
            let code = if outcome.stale { 3 } else { 0 };
            Ok((
                json!({
                    "lease_id": outcome.lease_id,
                    "owner": outcome.owner,
                    "generation": outcome.generation,
                    "reserved_micro_usd": outcome.reserved_micro_usd,
                    "stale": outcome.stale,
                    "rebooted": outcome.rebooted,
                }),
                code,
            ))
        }
        CapabilityCommand::BudgetAdmit { input } => {
            let payload = read_input_json(input)?;
            let root = expect_json_object(&payload, "budget admit payload")?;
            reject_unknown_keys(
                root,
                &["snapshot", "worst_case_uusd", "day_of_month"],
                "budget admit payload",
            )?;
            let s = payload
                .get("snapshot")
                .ok_or_else(|| CliError::Usage("missing `snapshot` object".to_owned()))?;
            let s_map = expect_json_object(s, "snapshot")?;
            reject_unknown_keys(
                s_map,
                &[
                    "fixed_overhead_uusd",
                    "month_spot_spent_uusd",
                    "month_reserved_uusd",
                    "today_spent_uusd",
                    "today_reserved_uusd",
                    "suspect_unreaped_count",
                    "active_lease_count",
                ],
                "snapshot",
            )?;
            let snapshot = BudgetSnapshot {
                fixed_overhead_uusd: req_u64(s, "fixed_overhead_uusd")?,
                month_spot_spent_uusd: req_u64(s, "month_spot_spent_uusd")?,
                month_reserved_uusd: req_u64(s, "month_reserved_uusd")?,
                today_spent_uusd: req_u64(s, "today_spent_uusd")?,
                today_reserved_uusd: req_u64(s, "today_reserved_uusd")?,
                suspect_unreaped_count: req_u64(s, "suspect_unreaped_count")?,
                active_lease_count: req_u64(s, "active_lease_count")?,
            };
            let worst_case_uusd = req_u64(&payload, "worst_case_uusd")?;
            let day_of_month = req_u32(&payload, "day_of_month")?;
            match evaluate_budget_admission(&snapshot, worst_case_uusd, day_of_month) {
                BudgetDecision::Admit {
                    worst_case_uusd,
                    projected_month_end_uusd,
                    remaining_soft_headroom_uusd,
                } => Ok((
                    json!({
                        "decision": "admit",
                        "worst_case_uusd": worst_case_uusd,
                        "projected_month_end_uusd": projected_month_end_uusd,
                        "remaining_soft_headroom_uusd": remaining_soft_headroom_uusd,
                    }),
                    0,
                )),
                BudgetDecision::Reject(reason) => Ok((
                    json!({
                        "decision": "reject",
                        "reject_reason": reason.as_str(),
                    }),
                    3,
                )),
            }
        }
        CapabilityCommand::RetryDecide { input } => {
            let payload = read_input_json(input)?;
            let root = expect_json_object(&payload, "retry decide payload")?;
            reject_unknown_keys(
                root,
                &[
                    "base_delay_ms",
                    "max_delay_ms",
                    "max_attempts",
                    "jitter_pct",
                    "attempt",
                    "seed_hex",
                ],
                "retry decide payload",
            )?;
            let base_delay_ms = req_u64(&payload, "base_delay_ms")?;
            let max_delay_ms = req_u64(&payload, "max_delay_ms")?;
            let max_attempts = req_u32(&payload, "max_attempts")?;
            let jitter_raw = req_u64(&payload, "jitter_pct")?;
            let jitter_pct = u8::try_from(jitter_raw)
                .map_err(|_| CliError::Usage("jitter_pct exceeds u8".to_owned()))?;
            let attempt = req_u32(&payload, "attempt")?;
            let seed = parse_digest_field(&payload, "seed_hex")?;
            let policy = RetryPolicy::new(base_delay_ms, max_delay_ms, max_attempts, jitter_pct);
            let eval = compute_retry_delay(policy, attempt, seed);
            let code = if eval.can_retry { 0 } else { 3 };
            Ok((
                json!({
                    "attempt": eval.attempt,
                    "max_attempts": eval.max_attempts,
                    "can_retry": eval.can_retry,
                    "delay_ms": eval.delay_ms,
                }),
                code,
            ))
        }
        CapabilityCommand::RequestIdDerive { seed_hex, input } => {
            let seed = match (seed_hex, input) {
                (Some(hex), _) => Digest::from_hex(hex)
                    .map_err(|_| CliError::Usage("invalid 64-hex --seed-hex".to_owned()))?,
                (None, Some(src)) => {
                    let payload = read_input_json(src)?;
                    let root = expect_json_object(&payload, "request-id derive payload")?;
                    reject_unknown_keys(root, &["seed_hex"], "request-id derive payload")?;
                    parse_digest_field(&payload, "seed_hex")?
                }
                (None, None) => {
                    return Err(CliError::Usage(
                        "request-id derive requires --seed-hex or --input".to_owned(),
                    ));
                }
            };
            let derived = derive_request_id(seed);
            let hex_bytes: String = derived.bytes.iter().map(|b| format!("{b:02x}")).collect();
            Ok((
                json!({
                    "uuid_like": derived.uuid_like,
                    "hex": hex_bytes,
                }),
                0,
            ))
        }
        CapabilityCommand::NixParseStorePath { path, input } => {
            let raw_path = match (path, input) {
                (Some(p), _) => p.clone(),
                (None, Some(src)) => {
                    let payload = read_input_json(src)?;
                    let root = expect_json_object(&payload, "nix parse-store-path payload")?;
                    reject_unknown_keys(root, &["path"], "nix parse-store-path payload")?;
                    req_str(&payload, "path")?.to_owned()
                }
                (None, None) => {
                    return Err(CliError::Usage(
                        "nix parse-store-path requires --path or --input".to_owned(),
                    ));
                }
            };
            match validate_store_path(&raw_path) {
                Ok(parsed) => Ok((
                    json!({
                        "valid": true,
                        "basename": parsed.basename,
                        "hash": parsed.hash,
                        "name": parsed.name,
                        "canonical_path": parsed.canonical_path,
                    }),
                    0,
                )),
                Err(err) => Ok((
                    json!({
                        "valid": false,
                        "error": err.to_string(),
                    }),
                    3,
                )),
            }
        }
        CapabilityCommand::DataplaneAssessFs { input } => {
            let payload = read_input_json(input)?;
            let root = expect_json_object(&payload, "dataplane assess-fs payload")?;
            reject_unknown_keys(
                root,
                &["fs_magic", "has_nocow", "role"],
                "dataplane assess-fs payload",
            )?;
            let fs_magic = req_u64(&payload, "fs_magic")?;
            let has_nocow = opt_bool_default(&payload, "has_nocow", false)?;
            let role = match req_str(&payload, "role")? {
                "control_plane_os" => DataplaneStorageRole::ControlPlaneOs,
                "direct_weight_stream" => DataplaneStorageRole::DirectWeightStream,
                "kv_cache_spill_slab" => DataplaneStorageRole::KvCacheSpillSlab,
                "raw_namespace_fiemap" => DataplaneStorageRole::RawNamespaceFiemap,
                other => return Err(CliError::Usage(format!("invalid role `{other}`"))),
            };
            let assessment = evaluate_dataplane_fs(fs_magic, has_nocow, role);
            match assessment {
                DataplaneFsAssessment::Satisfied => Ok((
                    json!({
                        "assessment": "satisfied",
                        "fs_magic": fs_magic,
                    }),
                    0,
                )),
                DataplaneFsAssessment::Indeterminate => Ok((
                    json!({
                        "assessment": "indeterminate",
                        "fs_magic": fs_magic,
                    }),
                    3,
                )),
                DataplaneFsAssessment::Variance(v) => {
                    let reason = match v {
                        DataplaneFsVariance::CowChecksumsAndLbaDrift => {
                            "cow_checksums_and_lba_drift"
                        }
                        DataplaneFsVariance::NoDataCowSnapshotCowOnce => {
                            "nodatacow_snapshot_cow_once"
                        }
                        DataplaneFsVariance::UnsupportedFilesystemMagic(_) => {
                            "unsupported_filesystem_magic"
                        }
                    };
                    Ok((
                        json!({
                            "assessment": "variance",
                            "reason": reason,
                            "fs_magic": fs_magic,
                        }),
                        3,
                    ))
                }
            }
        }
        CapabilityCommand::DataplaneValidateGguf { input } => {
            let payload = read_input_json(input)?;
            let root = expect_json_object(&payload, "dataplane validate-gguf payload")?;
            reject_unknown_keys(
                root,
                &[
                    "magic",
                    "version",
                    "alignment",
                    "data_offset",
                    "tensor_offsets",
                ],
                "dataplane validate-gguf payload",
            )?;
            let magic_str = opt_str_default(&payload, "magic", "GGUF")?;
            let magic_bytes = magic_str.as_bytes();
            let magic = if magic_bytes.len() == 4 {
                [
                    magic_bytes[0],
                    magic_bytes[1],
                    magic_bytes[2],
                    magic_bytes[3],
                ]
            } else {
                [0u8; 4]
            };
            let version = opt_u32_default(&payload, "version", GGUF_V3_VERSION)?;
            let alignment = req_u64(&payload, "alignment")?;
            let data_offset = req_u64(&payload, "data_offset")?;
            let raw_offsets = payload
                .get("tensor_offsets")
                .and_then(Value::as_array)
                .ok_or_else(|| CliError::Usage("missing `tensor_offsets` array".to_owned()))?;
            let mut offsets = Vec::with_capacity(raw_offsets.len());
            for item in raw_offsets {
                offsets.push(
                    item.as_u64()
                        .ok_or_else(|| CliError::Usage("invalid tensor offset".to_owned()))?,
                );
            }
            let layout = GgufV3Layout {
                magic: if magic == GGUF_MAGIC {
                    GGUF_MAGIC
                } else {
                    magic
                },
                version,
                alignment,
                data_offset,
            };
            match check_gguf_v3_alignment(layout, &offsets) {
                Ok(count) => Ok((
                    json!({
                        "valid": true,
                        "tensor_count": count,
                    }),
                    0,
                )),
                Err(err) => Ok((
                    json!({
                        "valid": false,
                        "error": err.to_string(),
                    }),
                    3,
                )),
            }
        }
        CapabilityCommand::SeamPlan { input } => {
            let payload = read_input_json(input)?;
            let root = expect_json_object(&payload, "seam plan payload")?;
            reject_unknown_keys(root, &["endpoints"], "seam plan payload")?;
            let raw_eps = payload
                .get("endpoints")
                .and_then(Value::as_array)
                .ok_or_else(|| CliError::Usage("missing `endpoints` array".to_owned()))?;
            struct OwnedEp {
                role: SovereignServiceRole,
                socket_path: String,
                dev_ingress_addr: Option<String>,
                probe: SocketProbeStatus,
            }
            let mut owned = Vec::with_capacity(raw_eps.len());
            for ep in raw_eps {
                let ep_map = expect_json_object(ep, "endpoint")?;
                reject_unknown_keys(
                    ep_map,
                    &["role", "socket_path", "dev_ingress_addr", "probe"],
                    "endpoint",
                )?;
                let role = match req_str(ep, "role")? {
                    "spindle" => SovereignServiceRole::Spindle,
                    "acumen" => SovereignServiceRole::Acumen,
                    "hexcore" => SovereignServiceRole::HexCore,
                    "milieu" => SovereignServiceRole::Milieu,
                    other => return Err(CliError::Usage(format!("invalid role `{other}`"))),
                };
                let probe = match req_str(ep, "probe")? {
                    "reachable" => SocketProbeStatus::Reachable,
                    "absent" => SocketProbeStatus::Absent,
                    "probe_failed" => SocketProbeStatus::ProbeFailed,
                    other => return Err(CliError::Usage(format!("invalid probe `{other}`"))),
                };
                owned.push(OwnedEp {
                    role,
                    socket_path: req_str(ep, "socket_path")?.to_owned(),
                    dev_ingress_addr: opt_nullable_str(ep, "dev_ingress_addr")?.map(str::to_owned),
                    probe,
                });
            }
            let obs: Vec<SeamEndpointObservation<'_>> = owned
                .iter()
                .map(|ep| SeamEndpointObservation {
                    role: ep.role,
                    socket_path: ep.socket_path.as_str(),
                    dev_ingress_addr: ep.dev_ingress_addr.as_deref(),
                    probe: ep.probe,
                })
                .collect();
            let report = evaluate_sovereign_seam(&obs);
            let assessment_str = match report.assessment {
                SovereignSeamAssessment::Satisfied => "satisfied",
                SovereignSeamAssessment::Variance(_) => "variance",
                SovereignSeamAssessment::Indeterminate(_) => "indeterminate",
            };
            match report.wiring_plan {
                Ok(plan) => {
                    let actions: Vec<&'static str> = plan
                        .as_slice()
                        .iter()
                        .map(|a| match a {
                            SeamActionKind::ProvisionSpindle => "ProvisionSpindle",
                            SeamActionKind::ProvisionAcumen => "ProvisionAcumen",
                            SeamActionKind::WireHexCore => "WireHexCore",
                            SeamActionKind::WireMilieu => "WireMilieu",
                        })
                        .collect();
                    Ok((
                        json!({
                            "ok": true,
                            "assessment": assessment_str,
                            "actions": actions,
                        }),
                        0,
                    ))
                }
                Err(err) => {
                    let detail = match err {
                        SeamPlanError::Indeterminate(
                            SeamIndeterminateReason::MissingRequiredObservation(_),
                        ) => "missing_required_observation",
                        SeamPlanError::Indeterminate(SeamIndeterminateReason::ProbeFailed(_)) => {
                            "probe_failed"
                        }
                        SeamPlanError::BoundaryViolation(
                            SeamVarianceReason::EphemeralOrInvalidSocketPath(_),
                        ) => "ephemeral_or_invalid_socket_path",
                        SeamPlanError::BoundaryViolation(
                            SeamVarianceReason::NonLoopbackDevIngress(_),
                        ) => "non_loopback_dev_ingress",
                        SeamPlanError::BoundaryViolation(_) => "boundary_violation",
                    };
                    Ok((
                        json!({
                            "ok": false,
                            "assessment": assessment_str,
                            "error_code": detail,
                            "error": err.to_string(),
                        }),
                        3,
                    ))
                }
            }
        }
        CapabilityCommand::HaldaPlanThreeTier { input } => {
            let payload = read_input_json(input)?;
            execute_halda_three_tier(&payload)
        }
        CapabilityCommand::HaldaPlan { input } => {
            let payload = read_input_json(input)?;
            execute_halda_edge(&payload)
        }
        CapabilityCommand::HaldaAdmitColdSlab { input } => {
            let payload = read_input_json(input)?;
            execute_halda_admit_cold_slab(&payload)
        }
        CapabilityCommand::SiliconPreflight { input } => {
            let payload = read_input_json(input)?;
            execute_silicon_preflight(&payload)
        }
        CapabilityCommand::SiliconGovern { input } => {
            let payload = read_input_json(input)?;
            execute_silicon_govern(&payload)
        }
        CapabilityCommand::SiliconGuardMegakernel { input } => {
            let payload = read_input_json(input)?;
            execute_silicon_guard_megakernel(&payload)
        }
        CapabilityCommand::SiliconGovernEdge { input } => {
            let payload = read_input_json(input)?;
            execute_silicon_govern_edge(&payload)
        }
        CapabilityCommand::SiliconGuardInterference { input } => {
            let payload = read_input_json(input)?;
            execute_silicon_guard_interference(&payload)
        }
        CapabilityCommand::SiliconAdmitMeshEndpoint { input } => {
            let payload = read_input_json(input)?;
            execute_silicon_admit_mesh_endpoint(&payload)
        }
        CapabilityCommand::SiliconAdmitRatchetPromotion { input } => {
            let payload = read_input_json(input)?;
            execute_silicon_admit_ratchet_promotion(&payload)
        }
        CapabilityCommand::SiliconCheckWholeMachineLease { input } => {
            let payload = read_input_json(input)?;
            execute_silicon_check_whole_machine_lease(&payload)
        }
        CapabilityCommand::DataplaneAdmitThreePipe { input } => {
            let payload = read_input_json(input)?;
            execute_dataplane_admit_three_pipe(&payload)
        }
        CapabilityCommand::ObservabilityPlanStore { input } => {
            let payload = read_input_json(input)?;
            execute_observability_plan_store(&payload)
        }
        CapabilityCommand::ObservabilityVerifyBarrier { input } => {
            let payload = read_input_json(input)?;
            execute_observability_verify_barrier(&payload)
        }
        CapabilityCommand::ObservabilityIngestSpindle { input } => {
            let payload = read_input_json(input)?;
            crate::observability_live::execute_observability_ingest_spindle(&payload)
        }
        CapabilityCommand::ObservabilityVerifyLive { input } => {
            let payload = read_input_json(input)?;
            crate::observability_live::execute_observability_verify_live(&payload)
        }
    }
}

fn cold_slab_error_code(err: ColdSlabError) -> &'static str {
    match err {
        ColdSlabError::ThreeTier(inner) => halda_three_tier_error_code(inner),
        ColdSlabError::InvalidColdSlabBudget => "invalid_cold_slab_budget",
        ColdSlabError::InvalidColdSlabWorkload => "invalid_cold_slab_workload",
        ColdSlabError::UnalignedColdSlab => "unaligned_cold_slab",
        ColdSlabError::Tier1HotExpertCapExceeded { .. } => "tier1_hot_expert_cap_exceeded",
        ColdSlabError::ZramIsolationViolated { .. } => "zram_isolation_violated",
        ColdSlabError::LesMtpPrefetchExceedsWindow { .. } => "les_mtp_prefetch_exceeds_window",
        ColdSlabError::ArithmeticOverflow => "arithmetic_overflow",
    }
}

fn execute_halda_admit_cold_slab(payload: &Value) -> Result<(Value, u8), CliError> {
    let root = expect_json_object(payload, "halda admit-cold-slab payload")?;
    reject_unknown_keys(
        root,
        &["budget", "workload"],
        "halda admit-cold-slab payload",
    )?;
    let b = payload.get("budget").ok_or_else(|| {
        CliError::Usage("halda admit-cold-slab requires `budget` object".to_owned())
    })?;
    let w = payload.get("workload").ok_or_else(|| {
        CliError::Usage("halda admit-cold-slab requires `workload` object".to_owned())
    })?;
    let b_map = expect_json_object(b, "budget")?;
    reject_unknown_keys(
        b_map,
        &[
            "t0_vram_budget_bytes",
            "t1_ram_budget_bytes",
            "t1_os_headroom_bytes",
            "t2_nvme_budget_bytes",
            "nvme_odirect_mib_per_s",
            "nvme_base_latency_us",
            "layer0_1_gpu_compute_us",
            "t1_max_hot_experts",
            "t1_zram_isolated",
            "les_mtp_overlap_window_us",
        ],
        "budget",
    )?;
    let w_map = expect_json_object(w, "workload")?;
    reject_unknown_keys(
        w_map,
        &[
            "t0_trunk_and_attention_bytes",
            "t0_mtp_head_bytes",
            "t0_hot_experts_bytes",
            "t1_hot_expert_pool_bytes",
            "t1_hot_expert_count",
            "zram_weight_spill_bytes",
            "t2_sgntegrm_bytes",
            "t2_skill_engram_bytes",
            "t2_sgntmoe_cold_bytes",
            "engram_vram_bytes",
            "engram_ram_bytes",
            "engram_step0_read_bytes",
            "cold_expert_prefetch_bytes",
        ],
        "workload",
    )?;

    let budget = ColdSlabBudget {
        three_tier: HaldaThreeTierBudget {
            t0_vram_budget_bytes: req_u64(b, "t0_vram_budget_bytes")?,
            t1_ram_budget_bytes: req_u64(b, "t1_ram_budget_bytes")?,
            t1_os_headroom_bytes: req_u64(b, "t1_os_headroom_bytes")?,
            t2_nvme_budget_bytes: req_u64(b, "t2_nvme_budget_bytes")?,
            nvme_odirect_mib_per_s: req_u32(b, "nvme_odirect_mib_per_s")?,
            nvme_base_latency_us: req_u32(b, "nvme_base_latency_us")?,
            layer0_1_gpu_compute_us: req_u32(b, "layer0_1_gpu_compute_us")?,
        },
        t1_max_hot_experts: opt_u32_default(b, "t1_max_hot_experts", HALDA_MAX_T1_HOT_EXPERTS)?,
        t1_zram_isolated: req_bool(b, "t1_zram_isolated")?,
        les_mtp_overlap_window_us: req_u32(b, "les_mtp_overlap_window_us")?,
    };
    let workload = ColdSlabWorkload {
        t0_trunk_and_attention_bytes: req_u64(w, "t0_trunk_and_attention_bytes")?,
        t0_mtp_head_bytes: opt_u64_default(w, "t0_mtp_head_bytes", 0)?,
        t0_hot_experts_bytes: opt_u64_default(w, "t0_hot_experts_bytes", 0)?,
        t1_hot_expert_pool_bytes: req_u64(w, "t1_hot_expert_pool_bytes")?,
        t1_hot_expert_count: req_u32(w, "t1_hot_expert_count")?,
        zram_weight_spill_bytes: opt_u64_default(w, "zram_weight_spill_bytes", 0)?,
        t2_sgntegrm_bytes: req_u64(w, "t2_sgntegrm_bytes")?,
        t2_skill_engram_bytes: opt_u64_default(w, "t2_skill_engram_bytes", 0)?,
        t2_sgntmoe_cold_bytes: req_u64(w, "t2_sgntmoe_cold_bytes")?,
        engram_vram_bytes: opt_u64_default(w, "engram_vram_bytes", 0)?,
        engram_ram_bytes: opt_u64_default(w, "engram_ram_bytes", 0)?,
        engram_step0_read_bytes: req_u64(w, "engram_step0_read_bytes")?,
        cold_expert_prefetch_bytes: req_u64(w, "cold_expert_prefetch_bytes")?,
    };

    match evaluate_cold_slab_admission(budget, workload) {
        Ok(plan) => Ok((
            json!({
                "ok": true,
                "t0_vram_used_bytes": plan.three_tier.t0_vram_used_bytes,
                "t0_vram_free_bytes": plan.three_tier.t0_vram_free_bytes,
                "t1_ram_used_bytes": plan.three_tier.t1_ram_used_bytes,
                "t1_ram_headroom_bytes": plan.three_tier.t1_ram_headroom_bytes,
                "t1_expert_count": plan.three_tier.t1_expert_count,
                "t2_nvme_used_bytes": plan.three_tier.t2_nvme_used_bytes,
                "t2_nvme_free_bytes": plan.three_tier.t2_nvme_free_bytes,
                "t2_sgntegrm_bytes": plan.t2_sgntegrm_bytes,
                "t2_skill_engram_bytes": plan.t2_skill_engram_bytes,
                "t2_sgntmoe_cold_bytes": plan.t2_sgntmoe_cold_bytes,
                "zram_weight_spill_bytes": plan.zram_weight_spill_bytes,
                "step0_engram_prefetch_us": plan.three_tier.step0_engram_prefetch_us,
                "cold_expert_prefetch_us": plan.cold_expert_prefetch_us,
                "les_mtp_prefetch_slack_us": plan.les_mtp_prefetch_slack_us,
            }),
            0,
        )),
        Err(err) => Ok((
            json!({
                "ok": false,
                "error_code": cold_slab_error_code(err),
                "error": err.to_string(),
            }),
            3,
        )),
    }
}

fn execute_silicon_guard_megakernel(payload: &Value) -> Result<(Value, u8), CliError> {
    let root = expect_json_object(payload, "silicon guard-megakernel payload")?;
    reject_unknown_keys(
        root,
        &[
            "gpu_class",
            "gpu_arch",
            "gpu",
            "sm_count",
            "max_active_blocks_per_sm",
            "requested_blocks",
            "doorbell_mode",
        ],
        "silicon guard-megakernel payload",
    )?;
    let gpu_raw = req_single_gpu_selector(payload, root)?;
    let gpu_class = match gpu_raw {
        "geforce_ampere_sm86"
        | "sm_86"
        | "rtx3050ti"
        | "rtx-3050-ti"
        | "RTX 3050 Ti Laptop"
        | "RTX 3050 Ti Laptop GPU" => GpuComputeClass::GeForceAmpereSm86,
        "unthrottled_other" | "other" | "H100 SXM" | "A100 80GB SXM" | "B200 SXM" | "L4"
        | "h100" | "a100" | "b200" | "g4" | "l4" | "sm_80" | "sm_89" | "sm_90" | "sm_90a"
        | "sm_100" | "sm_100a" | "sm_120" => GpuComputeClass::UnthrottledOther,
        other => return Err(CliError::Usage(format!("invalid gpu_class `{other}`"))),
    };

    let doorbell_mode = match req_str(payload, "doorbell_mode")? {
        "asymmetric_doorbell_only" => MegakernelDoorbellMode::AsymmetricDoorbellOnly,
        "pcie_gpu_spin_poll" => MegakernelDoorbellMode::PcieGpuSpinPoll,
        other => {
            return Err(CliError::Usage(format!("invalid doorbell_mode `{other}`")));
        }
    };

    let report = evaluate_megakernel_occupancy(&MegakernelLaunchSpec {
        gpu_class,
        sm_count: req_u32(payload, "sm_count")?,
        max_active_blocks_per_sm: req_u32(payload, "max_active_blocks_per_sm")?,
        requested_blocks: req_u32(payload, "requested_blocks")?,
        doorbell_mode,
    });

    let reject_reason = report.reject_reason.map(|r| match r {
        MegakernelRejectReason::InvalidLaunchGeometry => "invalid_launch_geometry",
        MegakernelRejectReason::Sm86HardwareOccupancyCapExceeded => {
            "sm86_hardware_occupancy_cap_exceeded"
        }
        MegakernelRejectReason::OccupancyDeadlockRisk => "occupancy_deadlock_risk",
        MegakernelRejectReason::PcieSpinPollForbidden => "pcie_spin_poll_forbidden",
    });
    let exit_code = if report.admitted { 0 } else { 3 };
    Ok((
        json!({
            "admitted": report.admitted,
            "assessment": assessment_label(report.assessment),
            "max_concurrent_blocks": report.max_concurrent_blocks,
            "occupancy_headroom_blocks": report.occupancy_headroom_blocks,
            "occupancy_safe": report.occupancy_safe,
            "doorbell_safe": report.doorbell_safe,
            "reject_reason": reject_reason,
        }),
        exit_code,
    ))
}

fn execute_silicon_govern_edge(payload: &Value) -> Result<(Value, u8), CliError> {
    let root = expect_json_object(payload, "silicon govern-edge payload")?;
    reject_unknown_keys(
        root,
        &[
            "requested_phase",
            "smu_pm_table_version",
            "smu_clocks",
            "observed_sm_clock_mhz",
            "health_signal",
            "amd_pstate_epp",
            "poller_scheduling",
        ],
        "silicon govern-edge payload",
    )?;
    let requested_phase = match req_str(payload, "requested_phase")? {
        "prefill" => SiliconPhase::Prefill,
        "decode_knee" => SiliconPhase::DecodeKnee,
        "hybrid_moe" => SiliconPhase::HybridMoE,
        other => {
            return Err(CliError::Usage(format!(
                "invalid requested_phase `{other}`"
            )));
        }
    };
    let smu_pm_table_version = opt_u32_default(
        payload,
        "smu_pm_table_version",
        RYZEN_SMU_PM_TABLE_VERSION_CEZANNE,
    )?;
    let smu_clocks = match payload.get("smu_clocks") {
        None | Some(Value::Null) => None,
        Some(Value::Object(c_map)) => {
            reject_unknown_keys(
                c_map,
                &["fclk_mhz", "uclk_mhz", "mclk_mhz", "socclk_mhz"],
                "smu_clocks",
            )?;
            let c = &payload["smu_clocks"];
            Some(SmuClockFrame {
                fclk_mhz: req_u32(c, "fclk_mhz")?,
                uclk_mhz: req_u32(c, "uclk_mhz")?,
                mclk_mhz: req_u32(c, "mclk_mhz")?,
                socclk_mhz: req_u32(c, "socclk_mhz")?,
            })
        }
        Some(_) => {
            return Err(CliError::Usage(
                "invalid `smu_clocks` (expected object or null)".to_owned(),
            ));
        }
    };
    let observed_sm_clock_mhz = opt_nullable_u32(payload, "observed_sm_clock_mhz")?;
    let health_signal = match opt_str_default(payload, "health_signal", "healthy")? {
        "healthy" => SiliconHealthSignal::Healthy,
        "abft_bit_flip" => SiliconHealthSignal::AbftBitFlip,
        "smid_canary_fault" => SiliconHealthSignal::SmidCanaryFault,
        "non_ecc_page_bit_rot" => SiliconHealthSignal::NonEccPageBitRot,
        "mercurial_core_stall" => SiliconHealthSignal::MercurialCoreStall,
        other => return Err(CliError::Usage(format!("invalid health_signal `{other}`"))),
    };
    let amd_pstate_epp = opt_nullable_str(payload, "amd_pstate_epp")?;
    let poller_scheduling = match payload.get("poller_scheduling") {
        None | Some(Value::Null) => None,
        Some(Value::Object(obj)) => match obj.get("policy").and_then(Value::as_str) {
            Some("sched_other") => {
                reject_unknown_keys(obj, &["policy"], "sched_other poller_scheduling")?;
                Some(PollerSchedulingPolicy::SchedOther)
            }
            Some("sched_fifo") => {
                reject_unknown_keys(obj, &["policy", "priority"], "sched_fifo poller_scheduling")?;
                let raw_prio = obj.get("priority").and_then(Value::as_u64).ok_or_else(|| {
                    CliError::Usage("sched_fifo requires integer `priority`".to_owned())
                })?;
                let priority = u8::try_from(raw_prio)
                    .map_err(|_| CliError::Usage("poller priority exceeds u8".to_owned()))?;
                Some(PollerSchedulingPolicy::SchedFifo { priority })
            }
            Some(other) => {
                return Err(CliError::Usage(format!(
                    "invalid poller_scheduling.policy `{other}`"
                )));
            }
            None => {
                return Err(CliError::Usage(
                    "poller_scheduling requires string `policy`".to_owned(),
                ));
            }
        },
        Some(_) => {
            return Err(CliError::Usage(
                "invalid `poller_scheduling` (expected object or null)".to_owned(),
            ));
        }
    };

    let mut gov = EdgeSiliconGovernor::new(EdgeSiliconGovernorConfig::default());
    let decision = advance_edge_silicon_governor(
        &mut gov,
        &EdgeSiliconSample {
            silicon: SiliconSample {
                requested_phase,
                smu_pm_table_version,
                smu_clocks,
                observed_sm_clock_mhz,
                health_signal,
            },
            amd_pstate_epp,
            poller_scheduling,
        },
    );

    let health_status = match decision.silicon_decision.health_status {
        SiliconHealthStatus::Healthy => "healthy",
        SiliconHealthStatus::Ratcheted => "ratcheted",
        SiliconHealthStatus::Quarantined => "quarantined",
    };
    let phase_str = match decision.silicon_decision.directive.phase {
        SiliconPhase::Prefill => "prefill",
        SiliconPhase::DecodeKnee => "decode_knee",
        SiliconPhase::HybridMoE => "hybrid_moe",
    };
    let exit_code = if decision.admitted { 0 } else { 3 };
    Ok((
        json!({
            "admitted": decision.admitted,
            "assessment": assessment_label(decision.assessment),
            "health_status": health_status,
            "amd_pstate_epp_performance": decision.amd_pstate_epp_performance,
            "fclk_locked": decision.fclk_locked,
            "poller_sched_fifo_admitted": decision.poller_sched_fifo_admitted,
            "fault_count": decision.silicon_decision.fault_count,
            "ratchet_steps": decision.silicon_decision.ratchet_steps,
            "directive": {
                "phase": phase_str,
                "target_sm_clock_mhz": decision.silicon_decision.directive.target_sm_clock_mhz,
                "target_mclk_mhz": decision.silicon_decision.directive.target_mclk_mhz,
                "target_fclk_mhz": decision.silicon_decision.directive.target_fclk_mhz,
                "target_stapm_mw": decision.silicon_decision.directive.target_stapm_mw,
                "sm_clock_floor_mhz": decision.silicon_decision.directive.sm_clock_floor_mhz,
            }
        }),
        exit_code,
    ))
}

fn execute_silicon_guard_interference(payload: &Value) -> Result<(Value, u8), CliError> {
    let root = expect_json_object(payload, "silicon guard-interference payload")?;
    reject_unknown_keys(
        root,
        &[
            "dram_channels",
            "cpu_microarch",
            "lsf_stream_op",
            "lsf_enabled",
            "rcl_enabled",
            "cows_enabled",
            "cows_kernel",
            "cows_max_tree_depth",
            "lar_enabled",
        ],
        "silicon guard-interference payload",
    )?;
    let dram_channels = opt_nullable_u8(payload, "dram_channels")?;
    let cpu_microarch = match opt_nullable_str(payload, "cpu_microarch")? {
        None => None,
        Some("amd_zen3") => Some(HostCpuMicroarch::AmdZen3),
        Some("intel_core") => Some(HostCpuMicroarch::IntelCore),
        Some(other) => {
            return Err(CliError::Usage(format!("invalid cpu_microarch `{other}`")));
        }
    };
    let lsf_stream_op = match opt_nullable_str(payload, "lsf_stream_op")? {
        None => None,
        Some("vmovntdqa") => Some(NonTemporalStreamOp::Vmovntdqa),
        Some("prefetch_nta") => Some(NonTemporalStreamOp::PrefetchNta),
        Some("temporal_default") => Some(NonTemporalStreamOp::TemporalDefault),
        Some(other) => {
            return Err(CliError::Usage(format!("invalid lsf_stream_op `{other}`")));
        }
    };
    let cows_kernel = match opt_nullable_str(payload, "cows_kernel")? {
        None => None,
        Some("fp32_bushy_tree_wy") => Some(CowsTreeKernel::Fp32BushyTreeWy),
        Some("sequential_fallback") => Some(CowsTreeKernel::SequentialFallback),
        Some(other) => {
            return Err(CliError::Usage(format!("invalid cows_kernel `{other}`")));
        }
    };
    let cows_max_tree_depth = opt_nullable_u8(payload, "cows_max_tree_depth")?;

    let report = evaluate_many_body_interference(&ManyBodyInterferenceObservation {
        dram_channels,
        cpu_microarch,
        lsf_stream_op,
        lsf_enabled: req_bool(payload, "lsf_enabled")?,
        rcl_enabled: req_bool(payload, "rcl_enabled")?,
        cows_enabled: req_bool(payload, "cows_enabled")?,
        cows_kernel,
        cows_max_tree_depth,
        lar_enabled: req_bool(payload, "lar_enabled")?,
    });

    let reject_reason = report.reject_reason.map(|r| match r {
        ManyBodyRejectReason::MissingOrInvalidTelemetry => "missing_or_invalid_telemetry",
        ManyBodyRejectReason::IncompatibleLsfStreamOp => "incompatible_lsf_stream_op",
        ManyBodyRejectReason::InvalidCowsTreeConfig => "invalid_cows_tree_config",
        ManyBodyRejectReason::SingleChannelManyBodyCollapse => "single_channel_many_body_collapse",
    });
    let exit_code = if report.admitted { 0 } else { 3 };
    Ok((
        json!({
            "admitted": report.admitted,
            "assessment": assessment_label(report.assessment),
            "lsf_valid": report.lsf_valid,
            "cows_valid": report.cows_valid,
            "single_channel_lar_rcl_active": report.single_channel_lar_rcl_active,
            "reject_reason": reject_reason,
        }),
        exit_code,
    ))
}

fn execute_silicon_admit_mesh_endpoint(payload: &Value) -> Result<(Value, u8), CliError> {
    let root = expect_json_object(payload, "silicon admit-mesh-endpoint payload")?;
    reject_unknown_keys(
        root,
        &[
            "bind_address",
            "credential_mode_octal",
            "token_entropy_bytes",
            "token_passed_via_cli_argv",
            "idle_unload_secs",
            "vram_free_mib",
            "parked_vram_used_mib",
        ],
        "silicon admit-mesh-endpoint payload",
    )?;

    let bind_address = match opt_nullable_str(payload, "bind_address")? {
        None => None,
        Some(raw) => {
            let parsed = raw
                .parse::<IpAddr>()
                .map_err(|_| CliError::Usage(format!("invalid bind_address `{raw}`")))?;
            Some(parsed)
        }
    };
    let credential_mode_octal =
        opt_nullable_credential_mode_octal(payload, "credential_mode_octal")?;
    let token_entropy_bytes = opt_nullable_u32(payload, "token_entropy_bytes")?;
    let token_passed_via_cli_argv = opt_nullable_bool(payload, "token_passed_via_cli_argv")?;
    let idle_unload_secs = opt_nullable_u32(payload, "idle_unload_secs")?;
    let vram_free_mib = opt_nullable_u32(payload, "vram_free_mib")?;
    let parked_vram_used_mib = opt_nullable_u32(payload, "parked_vram_used_mib")?;

    let report = evaluate_mesh_endpoint_admission(&MeshEndpointObservation {
        bind_address,
        credential_mode_octal,
        token_entropy_bytes,
        token_passed_via_cli_argv,
        idle_unload_secs,
        vram_free_mib,
        parked_vram_used_mib,
    });

    let address_class = report.address_class.map(|cls| match cls {
        BindAddressClass::Loopback => "loopback",
        BindAddressClass::PrivateEncryptedMesh => "private_encrypted_mesh",
        BindAddressClass::Wildcard => "wildcard",
        BindAddressClass::UnapprovedExposure => "unapproved_exposure",
    });
    let reject_reason = report.reject_reason.map(|reason| match reason {
        MeshEndpointRejectReason::MissingTelemetry => "missing_telemetry",
        MeshEndpointRejectReason::WildcardBindForbidden => "wildcard_bind_forbidden",
        MeshEndpointRejectReason::UnapprovedBindExposure => "unapproved_bind_exposure",
        MeshEndpointRejectReason::TokenInCliArgvForbidden => "token_in_cli_argv_forbidden",
        MeshEndpointRejectReason::UnsafeCredentialMode => "unsafe_credential_mode",
        MeshEndpointRejectReason::InsufficientTokenEntropy => "insufficient_token_entropy",
        MeshEndpointRejectReason::InvalidIdleUnloadWindow => "invalid_idle_unload_window",
        MeshEndpointRejectReason::InsufficientVramHeadroom => "insufficient_vram_headroom",
    });
    let exit_code = if report.admitted { 0 } else { 3 };
    Ok((
        json!({
            "admitted": report.admitted,
            "assessment": assessment_label(report.assessment),
            "address_class": address_class,
            "auth_required": report.auth_required,
            "auth_valid": report.auth_valid,
            "idle_unload_valid": report.idle_unload_valid,
            "vram_ready": report.vram_ready,
            "reject_reason": reject_reason,
        }),
        exit_code,
    ))
}

fn execute_silicon_admit_ratchet_promotion(payload: &Value) -> Result<(Value, u8), CliError> {
    let root = expect_json_object(payload, "silicon admit-ratchet-promotion payload")?;
    reject_unknown_keys(
        root,
        &[
            "incumbent_ns_per_tok",
            "candidate_ns_per_tok",
            "incumbent_dual_rail_uj_per_task",
            "candidate_dual_rail_uj_per_task",
            "eval_nll_delta_micro_nats",
            "vram_free_serving_mib",
            "vram_idle_parked_mib",
            "unpinned_power_verified",
            "realm_exposure",
            "private_vault_fds_open",
            "public_db_readonly",
            "mutation_routes_enabled",
            "public_to_private_citations",
        ],
        "silicon admit-ratchet-promotion payload",
    )?;

    let realm_exposure = match opt_str_no_null(payload, "realm_exposure")? {
        None => None,
        Some("public-internet") => Some(RealmExposureScope::PublicInternet),
        Some("private-mesh") => Some(RealmExposureScope::PrivateMesh),
        Some(other) => {
            return Err(CliError::Usage(format!(
                "invalid realm_exposure `{other}` (expected public-internet or private-mesh)"
            )));
        }
    };

    let report = evaluate_moiric_ratchet_custody(&MoiricRatchetCustodyObservation {
        incumbent_ns_per_tok: opt_u64_no_null(payload, "incumbent_ns_per_tok")?,
        candidate_ns_per_tok: opt_u64_no_null(payload, "candidate_ns_per_tok")?,
        incumbent_dual_rail_uj_per_task: opt_u64_no_null(
            payload,
            "incumbent_dual_rail_uj_per_task",
        )?,
        candidate_dual_rail_uj_per_task: opt_u64_no_null(
            payload,
            "candidate_dual_rail_uj_per_task",
        )?,
        eval_nll_delta_micro_nats: opt_nullable_i64(payload, "eval_nll_delta_micro_nats")?,
        vram_free_serving_mib: opt_u32_no_null(payload, "vram_free_serving_mib")?,
        vram_idle_parked_mib: opt_u32_no_null(payload, "vram_idle_parked_mib")?,
        unpinned_power_verified: opt_bool_no_null(payload, "unpinned_power_verified")?,
        realm_exposure,
        private_vault_fds_open: opt_u32_no_null(payload, "private_vault_fds_open")?,
        public_db_readonly: opt_bool_no_null(payload, "public_db_readonly")?,
        mutation_routes_enabled: opt_bool_no_null(payload, "mutation_routes_enabled")?,
        public_to_private_citations: opt_u32_no_null(payload, "public_to_private_citations")?,
    });

    let exposure_str = report.realm_exposure.map(|s| match s {
        RealmExposureScope::PrivateMesh => "private-mesh",
        RealmExposureScope::PublicInternet => "public-internet",
    });
    let reject_reason = report.reject_reason.map(|reason| match reason {
        MoiricRatchetRejectReason::MissingTelemetry => "missing_telemetry",
        MoiricRatchetRejectReason::PrivateVaultFdLeak => "private_vault_fd_leak",
        MoiricRatchetRejectReason::PublicDbNotReadOnly => "public_db_not_readonly",
        MoiricRatchetRejectReason::MutationRoutesEnabled => "mutation_routes_enabled",
        MoiricRatchetRejectReason::PublicToPrivateCitationLeak => "public_to_private_citation_leak",
        MoiricRatchetRejectReason::UnpinnedPowerUnverified => "unpinned_power_unverified",
        MoiricRatchetRejectReason::NonPositiveSiliconMetric => "non_positive_silicon_metric",
        MoiricRatchetRejectReason::EvalNllRegressionExceeded => "eval_nll_regression_exceeded",
        MoiricRatchetRejectReason::InsufficientServingVramReserve => {
            "insufficient_serving_vram_reserve"
        }
        MoiricRatchetRejectReason::IdleParkedVramNonZero => "idle_parked_vram_non_zero",
        MoiricRatchetRejectReason::SiliconMetricRegressed => "silicon_metric_regressed",
    });
    let exit_code = if report.admitted { 0 } else { 3 };
    Ok((
        json!({
            "admitted": report.admitted,
            "assessment": assessment_label(report.assessment),
            "realm_exposure": exposure_str,
            "ratchet_monotonic_improvement": report.ratchet_monotonic_improvement,
            "ratchet_non_regressing": report.ratchet_non_regressing,
            "realm_custody_verified": report.realm_custody_verified,
            "reject_reason": reject_reason,
        }),
        exit_code,
    ))
}

fn execute_silicon_check_whole_machine_lease(payload: &Value) -> Result<(Value, u8), CliError> {
    let root = expect_json_object(payload, "silicon check-whole-machine-lease payload")?;
    reject_unknown_keys(
        root,
        &[
            "l3_working_set_bytes",
            "ddr4_streamer_count",
            "l2_organ_ring_bytes",
            "t0_vram_mib",
            "battery_coast_exit_q16",
            "ram_buffer_spindle",
            "battery_coast_idle_nvme_write_bps",
        ],
        "silicon check-whole-machine-lease payload",
    )?;
    let obs = nomos_core::governor::WholeMachineLeaseObservation {
        l3_working_set_bytes: req_u64(payload, "l3_working_set_bytes")?,
        ddr4_streamer_count: u8::try_from(req_u64(payload, "ddr4_streamer_count")?)
            .map_err(|_| CliError::Usage("ddr4_streamer_count out of u8 range".to_owned()))?,
        l2_organ_ring_bytes: req_u64(payload, "l2_organ_ring_bytes")?,
        t0_vram_mib: u32::try_from(req_u64(payload, "t0_vram_mib")?)
            .map_err(|_| CliError::Usage("t0_vram_mib out of u32 range".to_owned()))?,
        battery_coast_exit_q16: u32::try_from(req_u64(payload, "battery_coast_exit_q16")?)
            .map_err(|_| CliError::Usage("battery_coast_exit_q16 out of u32 range".to_owned()))?,
        ram_buffer_spindle: req_bool(payload, "ram_buffer_spindle")?,
        battery_coast_idle_nvme_write_bps: req_u64(payload, "battery_coast_idle_nvme_write_bps")?,
    };
    let report = nomos_core::governor::evaluate_whole_machine_lease(&obs);
    Ok((
        json!({
            "ok": report.admitted,
            "admitted": report.admitted,
            "reject_reason": report.reject_reason.map(|r| r.as_str()),
        }),
        if report.admitted { 0 } else { 3 },
    ))
}

fn three_pipe_error_code(err: ThreePipeAdmissionError) -> &'static str {
    match err {
        ThreePipeAdmissionError::InvalidBudget => "invalid_budget",
        ThreePipeAdmissionError::InvalidPlacement => "invalid_placement",
        ThreePipeAdmissionError::ExpertPartitionMismatch { .. } => "expert_partition_mismatch",
        ThreePipeAdmissionError::Tier0VramHeadroomInsufficient { .. } => {
            "tier0_vram_headroom_insufficient"
        }
        ThreePipeAdmissionError::Tier1RamExceeded { .. } => "tier1_ram_exceeded",
        ThreePipeAdmissionError::UnalignedTier2NvmeSlab => "unaligned_tier2_nvme_slab",
        ThreePipeAdmissionError::Tier2NvmeExceeded { .. } => "tier2_nvme_exceeded",
        ThreePipeAdmissionError::ArithmeticOverflow => "arithmetic_overflow",
    }
}

fn execute_dataplane_admit_three_pipe(payload: &Value) -> Result<(Value, u8), CliError> {
    let root = expect_json_object(payload, "dataplane admit-three-pipe payload")?;
    reject_unknown_keys(
        root,
        &["budget", "placement"],
        "dataplane admit-three-pipe payload",
    )?;
    let b = payload.get("budget").ok_or_else(|| {
        CliError::Usage("dataplane admit-three-pipe requires `budget` object".to_owned())
    })?;
    let p = payload.get("placement").ok_or_else(|| {
        CliError::Usage("dataplane admit-three-pipe requires `placement` object".to_owned())
    })?;
    let b_map = expect_json_object(b, "budget")?;
    reject_unknown_keys(
        b_map,
        &[
            "t0_vram_budget_bytes",
            "t0_min_vram_headroom_bytes",
            "t1_ram_budget_bytes",
            "t1_os_headroom_bytes",
            "t2_nvme_budget_bytes",
        ],
        "budget",
    )?;
    let p_map = expect_json_object(p, "placement")?;
    reject_unknown_keys(
        p_map,
        &[
            "num_moe_layers",
            "total_experts_per_layer",
            "t0_vram_experts",
            "t1_ram_experts",
            "t2_nvme_experts",
            "t0_trunk_bytes",
            "t0_mtp_bytes",
            "t0_state_bytes",
            "t0_kv_bytes",
            "t0_expert_bytes",
            "t1_expert_bytes",
            "t2_nvme_slab_bytes_per_expert",
            "t2_nvme_slab_offset_bytes",
        ],
        "placement",
    )?;

    let budget = ThreePipeBudget {
        t0_vram_budget_bytes: req_u64(b, "t0_vram_budget_bytes")?,
        t0_min_vram_headroom_bytes: opt_u64_default(
            b,
            "t0_min_vram_headroom_bytes",
            THREE_PIPE_MIN_T0_VRAM_HEADROOM_BYTES,
        )?,
        t1_ram_budget_bytes: req_u64(b, "t1_ram_budget_bytes")?,
        t1_os_headroom_bytes: req_u64(b, "t1_os_headroom_bytes")?,
        t2_nvme_budget_bytes: req_u64(b, "t2_nvme_budget_bytes")?,
    };
    let placement = ThreePipeExpertPlacement {
        num_moe_layers: req_u32(p, "num_moe_layers")?,
        total_experts_per_layer: req_u32(p, "total_experts_per_layer")?,
        t0_vram_experts: req_u32(p, "t0_vram_experts")?,
        t1_ram_experts: req_u32(p, "t1_ram_experts")?,
        t2_nvme_experts: req_u32(p, "t2_nvme_experts")?,
        t0_trunk_bytes: req_u64(p, "t0_trunk_bytes")?,
        t0_mtp_bytes: req_u64(p, "t0_mtp_bytes")?,
        t0_state_bytes: req_u64(p, "t0_state_bytes")?,
        t0_kv_bytes: req_u64(p, "t0_kv_bytes")?,
        t0_expert_bytes: req_u64(p, "t0_expert_bytes")?,
        t1_expert_bytes: req_u64(p, "t1_expert_bytes")?,
        t2_nvme_slab_bytes_per_expert: req_u64(p, "t2_nvme_slab_bytes_per_expert")?,
        t2_nvme_slab_offset_bytes: opt_u64_default(p, "t2_nvme_slab_offset_bytes", 0)?,
    };

    match evaluate_three_pipe_expert_admission(&budget, &placement) {
        Ok(plan) => Ok((
            json!({
                "ok": true,
                "total_experts_per_layer": plan.total_experts_per_layer,
                "total_experts": plan.total_experts,
                "t0_vram_used_bytes": plan.t0_vram_used_bytes,
                "t0_vram_free_bytes": plan.t0_vram_free_bytes,
                "t1_ram_used_bytes": plan.t1_ram_used_bytes,
                "t1_ram_free_bytes": plan.t1_ram_free_bytes,
                "t2_nvme_used_bytes": plan.t2_nvme_used_bytes,
                "t2_nvme_free_bytes": plan.t2_nvme_free_bytes,
            }),
            0,
        )),
        Err(err) => Ok((
            json!({
                "ok": false,
                "error_code": three_pipe_error_code(err),
                "error": err.to_string(),
            }),
            3,
        )),
    }
}

fn execute_observability_plan_store(payload: &Value) -> Result<(Value, u8), CliError> {
    let root = expect_json_object(payload, "observability plan-store payload")?;
    reject_unknown_keys(
        root,
        &[
            "data_root",
            "reader_credential_file",
            "detached_persistent_disk",
            "mount_is_tmpfs",
            "quota_bytes",
            "projection_quota_bytes",
            "listen_addr",
            "listen_port",
            "max_connections",
            "termination_action",
            "auto_delete_data_disk",
            "origins",
        ],
        "observability plan-store payload",
    )?;

    let data_root = req_str(payload, "data_root")?.to_owned();
    let default_reader_cred = format!("{data_root}/credentials/reader.tok");
    let reader_credential_file =
        opt_str_default(payload, "reader_credential_file", &default_reader_cred)?.to_owned();
    let listen_raw = req_str(payload, "listen_addr")?;
    let listen_addr: IpAddr = listen_raw.parse().map_err(|_| {
        CliError::Usage(format!("invalid IP literal `listen_addr`: `{listen_raw}`"))
    })?;
    let termination_action = match req_str(payload, "termination_action")? {
        "STOP" | "stop" => SpotTerminationAction::Stop,
        "DELETE" | "delete" => SpotTerminationAction::Delete,
        other => {
            return Err(CliError::Usage(format!(
                "invalid `termination_action` `{other}` (expected STOP|DELETE)"
            )));
        }
    };
    let raw_origins = payload
        .get("origins")
        .and_then(Value::as_array)
        .ok_or_else(|| CliError::Usage("missing `origins` array".to_owned()))?;
    let mut origins = Vec::with_capacity(raw_origins.len());
    for item in raw_origins {
        let map = expect_json_object(item, "origin entry")?;
        reject_unknown_keys(map, &["origin_id", "credential_file"], "origin entry")?;
        origins.push(SpindleOriginSpec {
            origin_id: req_str(item, "origin_id")?.to_owned(),
            credential_file: req_str(item, "credential_file")?.to_owned(),
        });
    }

    let profile = ObservabilityStoreProfile {
        data_root,
        reader_credential_file,
        detached_persistent_disk: req_bool(payload, "detached_persistent_disk")?,
        mount_is_tmpfs: opt_bool_default(payload, "mount_is_tmpfs", false)?,
        quota_bytes: req_u64(payload, "quota_bytes")?,
        projection_quota_bytes: req_u64(payload, "projection_quota_bytes")?,
        listen_addr,
        listen_port: req_u16(payload, "listen_port")?,
        max_connections: req_u16(payload, "max_connections")?,
        termination_action,
        auto_delete_data_disk: req_bool(payload, "auto_delete_data_disk")?,
        origins,
    };

    match plan_cloud_observability_store(&profile) {
        Ok(plan) => {
            let enrolled: Vec<Value> = plan
                .enrolled_origins
                .iter()
                .map(|o| {
                    json!({
                        "origin_id": o.origin_id,
                        "credential_file": o.credential_file,
                    })
                })
                .collect();
            let nodes: Vec<Value> = plan
                .enrolled_origins
                .iter()
                .map(|o| {
                    json!({
                        "origin": o.origin_id,
                        "credential_file": o.credential_file,
                    })
                })
                .collect();
            Ok((
                json!({
                    "ok": true,
                    "canonical_dir": plan.canonical_dir,
                    "projection_dir": plan.projection_dir,
                    "telemetry_dir": plan.telemetry_dir,
                    "reader_credential_file": plan.reader_credential_file,
                    "listen_endpoint": plan.listen_endpoint,
                    "max_connections": plan.max_connections,
                    "quota_bytes": plan.quota_bytes,
                    "projection_quota_bytes": plan.projection_quota_bytes,
                    "termination_action": plan.termination_action.as_str(),
                    "auto_delete_data_disk": plan.auto_delete_data_disk,
                    "enrolled_origins": enrolled,
                    "server_config": {
                        "listen": plan.listen_endpoint,
                        "storage": plan.canonical_dir,
                        "projection": plan.projection_dir,
                        "quota_bytes": plan.quota_bytes,
                        "projection_quota_bytes": plan.projection_quota_bytes,
                        "reader_credential_file": plan.reader_credential_file,
                        "nodes": nodes,
                        "engine_endpoint": Value::Null,
                        "max_connections": plan.max_connections,
                    },
                }),
                0,
            ))
        }
        Err(reason) => Ok((
            json!({
                "ok": false,
                "reject_reason": reason.as_str(),
                "error": reason.to_string(),
            }),
            3,
        )),
    }
}

fn execute_observability_verify_barrier(payload: &Value) -> Result<(Value, u8), CliError> {
    let root = expect_json_object(payload, "observability verify-barrier payload")?;
    reject_unknown_keys(
        root,
        &[
            "authority_match",
            "origin_enrolled",
            "observed_gaps",
            "truncated",
            "required_record_id",
            "canonical_frontier",
            "projection_frontier",
        ],
        "observability verify-barrier payload",
    )?;
    let obs = EvidenceBarrierObservation {
        authority_match: req_bool(payload, "authority_match")?,
        origin_enrolled: req_bool(payload, "origin_enrolled")?,
        observed_gaps: req_u64(payload, "observed_gaps")?,
        truncated: req_bool(payload, "truncated")?,
        required_record_id: req_u64(payload, "required_record_id")?,
        canonical_frontier: req_u64(payload, "canonical_frontier")?,
        projection_frontier: req_u64(payload, "projection_frontier")?,
    };
    let verdict = evaluate_observability_evidence_barrier(&obs);
    if verdict.checkable {
        Ok((
            json!({
                "ok": true,
                "checkable": true,
                "assessment": "satisfied",
                "reject_reason": Value::Null,
                "required_record_id": verdict.required_record_id,
                "canonical_frontier": verdict.canonical_frontier,
                "projection_frontier": verdict.projection_frontier,
            }),
            0,
        ))
    } else {
        let code = verdict.reject_reason.map(|r| r.as_str());
        Ok((
            json!({
                "ok": false,
                "checkable": false,
                "assessment": "variance",
                "variance": "broken",
                "reject_reason": code,
                "required_record_id": verdict.required_record_id,
                "canonical_frontier": verdict.canonical_frontier,
                "projection_frontier": verdict.projection_frontier,
            }),
            3,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signet_emit_topology_and_anvil_lockout_shapes_execute_cleanly() {
        let signet_emit = json!({
            "ok": true,
            "adapter": "qwen4",
            "num_hidden_layers": 40,
            "num_experts": 256,
            "phrase_slab_layers": [1, 14]
        });
        let (out, code) = execute_halda_three_tier(&signet_emit).expect("signet emit");
        assert_eq!(code, 0);
        assert_eq!(out["ok"], true);
        assert_eq!(out["engram_vram_bytes"], 0);
        assert_eq!(out["t1_expert_count"], 256);

        let signet_dense = json!({
            "num_hidden_layers": 8,
            "num_experts": 0,
            "phrase_slab_layers": [1]
        });
        let (dense_out, dense_code) =
            execute_halda_three_tier(&signet_dense).expect("signet dense");
        assert_eq!(dense_code, 0);
        assert_eq!(dense_out["t1_ram_used_bytes"], 0);

        assert!(execute_halda_three_tier(&json!({})).is_err());

        let anvil_rerouted = json!({
            "ok": false,
            "status": "rerouted",
            "gpu": "RTX 3050 Ti Laptop GPU"
        });
        let (preflight_out, preflight_code) =
            execute_silicon_preflight(&anvil_rerouted).expect("anvil lockout");
        assert_eq!(preflight_code, 3);
        assert_eq!(preflight_out["sm86_fp16_fp32_throttled"], true);
        assert_eq!(preflight_out["assessment"], "indeterminate");
    }

    #[test]
    fn parse_guards_reject_missing_required_inputs_and_flags() {
        let s = |v: &[&str]| v.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
        assert!(parse_request_id_derive_args(&s(&[])).is_err());
        assert!(parse_nix_store_path_args(&s(&[])).is_err());
        assert!(parse_capability_subcommand("halda", &s(&[])).is_err());
        assert!(parse_capability_subcommand("halda", &s(&["unknown"])).is_err());
        assert!(parse_capability_subcommand("dataplane", &s(&["validate-gguf"])).is_err());
    }

    #[test]
    fn credential_mode_octal_boundaries_enforced() {
        assert_eq!(
            opt_nullable_credential_mode_octal(&json!({"m": 0o7777}), "m").expect("max mode"),
            Some(0o7777)
        );
        assert!(opt_nullable_credential_mode_octal(&json!({"m": 0o7777 + 1}), "m").is_err());
        assert_eq!(
            opt_nullable_credential_mode_octal(&json!({"m": "400"}), "m").expect("3-digit"),
            Some(0o400)
        );
        assert_eq!(
            opt_nullable_credential_mode_octal(&json!({"m": "0777"}), "m").expect("4-digit 0..7"),
            Some(0o777)
        );
        assert!(opt_nullable_credential_mode_octal(&json!({"m": "40"}), "m").is_err());
        assert!(opt_nullable_credential_mode_octal(&json!({"m": "04000"}), "m").is_err());
        assert!(opt_nullable_credential_mode_octal(&json!({"m": "0/00"}), "m").is_err());
        assert!(opt_nullable_credential_mode_octal(&json!({"m": "0800"}), "m").is_err());
    }
}
