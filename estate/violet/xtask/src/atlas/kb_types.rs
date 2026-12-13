//! Typed serializable projections for Violet's STRICT v2 knowledge database.

use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct KbSnapshot {
    pub review_date: String,
    pub counts: KbCounts,
    pub frontier: Vec<FrontierRow>,
    pub study_plan: Vec<StudyPlanRow>,
    pub needs_review: Vec<NeedsReviewRow>,
    pub dead_ends: Vec<DeadEndRow>,
    pub analyses: Vec<AnalysisRow>,
    pub lineage: Vec<LineageRow>,
    pub support_groups: Vec<SupportGroupRow>,
    pub storage_bundles: Vec<StorageBundleRow>,
    pub records: Vec<RecordSummaryRow>,
}

#[derive(Debug, Serialize)]
pub struct KbCounts {
    pub total_records: i64,
    pub live_records: i64,
    pub revoked_records: i64,
    pub collapsed_records: i64,
    pub experiments: i64,
    pub analyses: i64,
    pub metric_cells: i64,
    pub lineage_edges: i64,
    pub support_groups: i64,
    pub storage_bundles: i64,
}

#[derive(Debug, Serialize)]
pub struct FrontierRow {
    pub position: i64,
    pub study: String,
    pub current_position: String,
    pub owner: String,
    pub model: String,
    pub next_decision: String,
    pub prerequisites_satisfied: bool,
}

#[derive(Debug, Serialize)]
pub struct StudyPlanRow {
    pub position: i64,
    pub id: String,
    pub family: String,
    pub current_position: String,
    pub owner: String,
    pub model: String,
    pub policy_revision: String,
    pub ram_bytes: i64,
    pub vram_bytes: i64,
    pub next_decision: String,
    pub question: String,
}

#[derive(Debug, Serialize)]
pub struct NeedsReviewRow {
    pub record_id: String,
    pub kind: String,
    pub support_status: String,
    pub surviving_groups: i64,
    pub total_groups: i64,
    pub collapsed_groups: i64,
    pub is_live: bool,
    pub detail: String,
}

#[derive(Debug, Serialize)]
pub struct DeadEndRow {
    pub seq_order: Option<i64>,
    pub record_id: String,
    pub study: String,
    pub relation: String,
    pub disposition: String,
    pub reason: String,
    pub reopen_trigger: String,
}

#[derive(Debug, Serialize)]
pub struct AnalysisRow {
    pub analysis_id: String,
    pub study: String,
    pub cohort_id: String,
    pub challenger_arm: String,
    pub control_arm: String,
    pub point_delta: Option<f64>,
    pub canonical_status: String,
    pub disposition: String,
    pub estimand: String,
    pub is_live: bool,
}

#[derive(Debug, Serialize)]
pub struct LineageRow {
    pub seq_order: i64,
    pub edge_id: String,
    pub as_of: String,
    pub actor: String,
    pub source_id: String,
    pub relation: String,
    pub target_id: String,
    pub target_disposition: String,
    pub reason: String,
    pub reopen_trigger: String,
}

#[derive(Debug, Serialize)]
pub struct SupportGroupRow {
    pub group_id: String,
    pub record_id: String,
    pub rationale: String,
    pub premises: String,
    pub group_surviving: bool,
}

#[derive(Debug, Serialize)]
pub struct StorageBundleRow {
    pub bundle_id: String,
    pub tier: String,
    pub custody_class: String,
    pub status: String,
    pub exclusive_bytes: i64,
    pub local_path: String,
    pub remote_path: String,
}

#[derive(Debug, Serialize)]
pub struct RecordSummaryRow {
    pub id: String,
    pub kind: String,
    pub origin: String,
    pub body: String,
    pub is_live: bool,
    pub is_revoked: bool,
    pub is_collapsed: bool,
}
