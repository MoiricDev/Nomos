//! Frozen pre-curation baseline constants, retrieval intents, and successor mappings.

use serde::Serialize;

pub const BASELINE_DB_SHA256: &str =
    "ca771511290500233d943727f5a36b50251c549417615ac00403b34824733d76";

pub const SECTION1_WITHDRAWALS: &[&str] = &[
    "C-001", "C-002", "C-003", "C-005", "C-006", "C-007", "C-008", "C-009", "C-010", "C-011",
    "C-013", "C-014", "C-015", "C-016", "D-001", "D-002", "D-003", "D-004", "D-005", "D-006",
    "D-007", "D-008", "D-009", "D-010", "R-NO-CODE", "R-MONOREPO", "R-GPU-PRIMARY", "R-4GIB",
    "LAB", "HW-RAM", "HW-BUDGET", "HW-ENFORCE", "HW-GRAD", "HW-BACKEND", "HW-DEVICE-Q", "W-00",
    "W-01", "W-02", "W-03", "W-04", "W-05", "W-06", "W-07", "W-08", "W-09", "W-10", "H-001",
    "H-002", "H-003", "H-010", "F-20", "V-POLICY",
];

#[derive(Serialize)]
pub struct IntentSpec {
    pub name: &'static str,
    pub queries: [&'static str; 3],
    pub sufficient: &'static [&'static str],
    pub obsolete: &'static [&'static str],
    pub scoped_negatives: Option<&'static [&'static str]>,
}

/// Frozen 12-intent x 3-query benchmark using strictly proposition-level sufficient IDs
/// and `None` (excluded from negative-witness denominator) for non-negative policy/choice intents.
pub const INTENTS: &[IntentSpec] = &[
    IntentSpec {
        name: "current_gpu_cap",
        queries: [
            "3,584 MiB dmem",
            "effective worker VRAM ceiling",
            "4096 MiB allocation budget",
        ],
        sufficient: &["F-183", "AN-X00-GPU-ENFORCE", "V-X00-V3-GATE", "V-POLICY-V3"],
        obsolete: &["HW-BUDGET", "F-20", "V-POLICY", "D-004", "C-011", "R-4GIB"],
        scoped_negatives: None,
    },
    IntentSpec {
        name: "old_driver_refusal",
        queries: [
            "615.78.08 driver 125",
            "driver 615.78.08 differed",
            "CUDA 13.4 compatibility",
        ],
        sufficient: &["F-26"],
        obsolete: &["HW-DEVICE-Q"],
        scoped_negatives: Some(&["F-26"]),
    },
    IntentSpec {
        name: "backend_choice",
        queries: [
            "Candle selected training",
            "Candle Burn CPU parity",
            "Burn/CubeCL primary spike",
        ],
        sufficient: &["AN-X01-BACKEND", "F-38", "V-X01-BACKEND-SELECTION"],
        obsolete: &["HW-BACKEND", "D-005", "C-016"],
        scoped_negatives: None,
    },
    IntentSpec {
        name: "planner_deficit",
        queries: [
            "13.05 percentage points",
            "latent planner lookup-table",
            "Lower JEPA one-step",
        ],
        sufficient: &["AN-X03-PLANNER", "F-05", "F-182"],
        obsolete: &["C-002", "H-001"],
        scoped_negatives: Some(&["AN-X03-PLANNER", "F-05"]),
    },
    IntentSpec {
        name: "masked_equal_deadline",
        queries: [
            "AN-X04-MASKED",
            "masked grammar equal-deadline",
            "H100 RTX 3060 throughput",
        ],
        sufficient: &["AN-X04-MASKED", "F-65"],
        obsolete: &["C-005", "H-002"],
        scoped_negatives: Some(&["AN-X04-MASKED", "F-65"]),
    },
    IntentSpec {
        name: "x06_learned_energy",
        queries: [
            "X-06 Ranking trajectories",
            "exact enumeration fitted control",
            "23,365 paths",
        ],
        sufficient: &["F-86"],
        obsolete: &[],
        scoped_negatives: Some(&["F-86"]),
    },
    IntentSpec {
        name: "x13_integration_gate",
        queries: [
            "CleanUp World transfer gate",
            "witness headroom integration",
            "optional interface qualification",
        ],
        sufficient: &["AN-X13-WITNESS-HEADROOM", "F-91", "F-143", "V-D-CLEANUP-COMPILE"],
        obsolete: &["H-003", "W-09"],
        scoped_negatives: Some(&["AN-X13-WITNESS-HEADROOM"]),
    },
    IntentSpec {
        name: "x14_retrieval_evidence",
        queries: [
            "typed traversal BM25",
            "Harness2 GraphRAG retrieval",
            "no implementation Research",
        ],
        sufficient: &["AN-X14-RETRIEVAL", "F-24", "F-25", "F-29", "F-79"],
        obsolete: &["W-10", "R-NO-CODE"],
        scoped_negatives: Some(&["F-25"]),
    },
    IntentSpec {
        name: "x29_invalid_memory",
        queries: [
            "LongMemEval question_date",
            "X-29 temporal memory",
            "AN-X29-LONGMEMEVAL-CONFOUND",
        ],
        sufficient: &["AN-X29-LONGMEMEVAL-DIAGNOSIS", "F-56"],
        obsolete: &["AN-X29-LONGMEMEVAL-CONFOUND", "V-X29-MEMORY-NATIVE", "V-X29-MEMORY-QUERY"],
        scoped_negatives: Some(&["AN-X29-LONGMEMEVAL-DIAGNOSIS", "F-56"]),
    },
    IntentSpec {
        name: "x30_placement_comparator",
        queries: [
            "PushT geometry LeWM IoU",
            "LeWM visual forecast",
            "V-D-LEWM-PAIR-READOUT",
        ],
        sufficient: &[
            "V-D-PUSHT-FIXED-GEOMETRY",
            "AN-X30-LEWM-C002",
            "AN-X30-PAIR-VS-CALIBRATED-GEOMETRY",
            "F-164",
        ],
        obsolete: &[
            "V-D-LEWM-GOAL-OBJECTIVE",
            "V-D-LEWM-POSE-READOUT",
            "V-D-LEWM-PAIR-READOUT",
        ],
        scoped_negatives: Some(&["AN-X30-LEWM-C002", "F-164"]),
    },
    IntentSpec {
        name: "x32_semantic_support",
        queries: [
            "trusted card contradictory",
            "video semantic support BM25",
            "V-D-X32-CLAIM-SUPPORT",
        ],
        sufficient: &[
            "AN-X32-SOURCE-SUPPORT-COUNTEREXAMPLE",
            "V-D-X32-KEEP-ELIGIBLE-CONTEXT",
            "F-169",
            "F-179",
            "F-185",
        ],
        obsolete: &[
            "AN-X32-TRUSTED-CARD-GATE",
            "V-D-X32-CLAIM-SUPPORT",
            "V-D-X32-CLAIM-EXTRACTION-CLOSED",
            "V-D-X32-CLAIM-SEPARATE-STAGES",
        ],
        scoped_negatives: Some(&["AN-X32-SOURCE-SUPPORT-COUNTEREXAMPLE", "F-169"]),
    },
    IntentSpec {
        name: "x39_x41_charter",
        queries: [
            "x39-15b-full-k1 equivalent_rewrite",
            "Leonardo X-41 rewrite",
            "qwen05b-lora-k1 confirm",
        ],
        sufficient: &[
            "V-D-X40-ASTRA-CHARTER",
            "AN-X39-15B-FLYWHEEL-VS-B0-WITNESS",
            "AN-X39-15B-FLYWHEEL-COVERAGE-VS-B0",
            "AN-X35-ZERO-SHOT-OBSERVATION",
            "AN-X37-05B-TOP6-OBSERVATION",
        ],
        obsolete: &[
            "AN-X35-ZERO-SHOT-FRONTEND",
            "AN-X37-FLYWHEEL-VS-B0-WITNESS",
            "AN-X35-DIRECT-SAT-ADMISSION",
        ],
        scoped_negatives: Some(&[
            "AN-X35-ZERO-SHOT-OBSERVATION",
            "AN-X37-05B-TOP6-OBSERVATION",
        ]),
    },
];

pub const EPOCH_DEFINITIONS: &[(&str, &[&str])] = &[
    ("epoch_1_infra_world", &["X-00", "X-01", "X-02", "X-21", "X-22"]),
    ("epoch_2_falsifications", &["X-03", "X-04", "X-05", "X-06", "X-07", "X-08", "X-15", "X-16", "X-17", "X-18", "X-19", "X-20"]),
    ("epoch_3_composition_atlas", &["X-23", "X-24", "X-25", "X-26", "X-27"]),
    ("epoch_4_assurance_audits", &["X-09", "X-10", "X-11", "X-12", "X-28", "X-29", "X-30", "X-31", "X-32"]),
    ("epoch_5_leonardo_scale", &["X-33", "X-34", "X-35", "X-36", "X-38", "X-37", "X-39", "X-40"]),
    ("epoch_6_unsettled_gates", &["X-14", "X-13"]),
];

pub const HISTORICAL_SHARDS: &[&str] = &[
    "knowledge/records/epoch1_backfill.json",
    "knowledge/records/wave1_x33_x34_x36.json",
    "knowledge/records/wave2_x35.json",
    "knowledge/records/wave3_x37_x38.json",
    "knowledge/records/wave4_x39.json",
    "knowledge/records/wave5_x40.json",
    "knowledge/records/wave5_kb_curation.json",
];

pub const EXPECTED_SUCCESSORS: &[(&str, &str)] = &[
    ("C-001", "F-01"), ("C-002", "F-05"), ("C-003", "AN-X40-KB-EPISTEMIC-ABLATION"),
    ("C-005", "F-65"), ("C-006", "AN-X33-FORMAL-AND-KB"), ("C-007", "AN-X11-INCOMPLETE"),
    ("C-008", "AN-X08-REPLAY"), ("C-009", "S-U01"), ("C-010", "S-R05"),
    ("C-011", "F-183"), ("C-013", "S-R01"), ("C-014", "S-R05"),
    ("C-015", "AN-X10-CAUSAL-LOSS"), ("C-016", "AN-X01-BACKEND"),
    ("D-001", "V-D-X40-ASTRA-CHARTER"), ("D-002", "F-184"), ("D-003", "V-D-X40-ASTRA-CHARTER"),
    ("D-004", "V-D-X40-ASTRA-CHARTER"), ("D-005", "V-D-X40-ASTRA-CHARTER"), ("D-006", "V-D-X40-ASTRA-CHARTER"),
    ("D-007", "F-186"), ("D-008", "F-187"), ("D-009", "V-D-X40-ASTRA-CHARTER"),
    ("D-010", "V-D-X40-ASTRA-CHARTER"), ("R-NO-CODE", "V-D-X40-ASTRA-CHARTER"), ("R-MONOREPO", "V-D-X40-ASTRA-CHARTER"),
    ("R-GPU-PRIMARY", "F-183"), ("R-4GIB", "F-183"), ("LAB", "V-D-X40-ASTRA-CHARTER"),
    ("HW-RAM", "F-183"), ("HW-BUDGET", "F-183"), ("HW-ENFORCE", "F-183"),
    ("HW-GRAD", "F-183"), ("HW-BACKEND", "AN-X01-BACKEND"), ("HW-DEVICE-Q", "F-183"),
    ("W-00", "V-D-X40-ASTRA-CHARTER"), ("W-01", "V-D-X40-ASTRA-CHARTER"), ("W-02", "V-D-X40-ASTRA-CHARTER"),
    ("W-03", "V-D-X40-ASTRA-CHARTER"), ("W-04", "V-D-X40-ASTRA-CHARTER"), ("W-05", "V-D-X40-ASTRA-CHARTER"),
    ("W-06", "V-D-X40-ASTRA-CHARTER"), ("W-07", "V-D-X40-ASTRA-CHARTER"), ("W-08", "V-D-X40-ASTRA-CHARTER"),
    ("W-09", "V-D-X40-ASTRA-CHARTER"), ("W-10", "V-D-X40-ASTRA-CHARTER"), ("H-001", "AN-X03-PLANNER"),
    ("H-002", "AN-X04-MASKED"), ("H-003", "AN-X07-HANDOFF"), ("H-010", "F-183"),
    ("F-20", "F-183"), ("V-POLICY", "F-183"),
];
