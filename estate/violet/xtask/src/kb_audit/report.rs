//! Serializable report types for `xtask kb-audit`.

use std::collections::BTreeMap;

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct AuditReport {
    pub schema: String,
    pub review_date: String,
    pub sqlite_version: String,
    pub baseline_git_commit: String,
    pub source_git_commit: String,
    pub baseline_db_sha256: String,
    pub curated_db_logical_sha256: String,
    pub inputs_sha256: String,
    pub code_sha256: String,
    pub judgments_sha256: String,
    pub gates: AuditGates,
    pub experiment_a: ExperimentAReport,
    pub experiment_b: ExperimentBReport,
    pub experiment_c: ExperimentCReport,
    pub experiment_d: ExperimentDReport,
    pub experiment_e: ExperimentEReport,
    pub experiment_f: ExperimentFReport,
}

#[derive(Debug, Clone, Serialize)]
pub struct AuditGates {
    pub sql_rust_closure_parity: bool,
    pub cli_atlas_sql_parity: bool,
    pub zero_live_edges_collapsed_endpoints: bool,
    pub zero_unbacked_live_analyses: bool,
    pub zero_unbacked_current_decisions: bool,
    pub zero_unbacked_live_claims: bool,
    pub zero_orphan_sources: bool,
    pub zero_unresolved_needs_review: bool,
    pub x32_diamond_bug_repaired: bool,
    pub diamond_and_shared_root_cuts_ok: bool,
    pub fts_over_200_suppressed_passes: bool,
    pub active_overlays_consistent: bool,
    pub all_54_prerequisites_topological: bool,
    pub exact_id_and_successor_gate: bool,
    pub exp_e_oracle_and_provenance_ok: bool,
    pub sql_direct_write_cycles_rejected: bool,
    pub sql_newline_ids_rejected: bool,
    pub sql_null_ids_rejected: bool,
    pub sql_cascade_over_4096_passes: bool,
    pub direct_write_f168_rollback_ok: bool,
    pub retrieval_gate_passed: bool,
    pub all_passed: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct StructuralStageRow {
    pub stage: String,
    pub total_records: usize,
    pub live_records: usize,
    pub collapsed_records: usize,
    pub collapsed_ordinary_edges: usize,
    pub live_by_kind: BTreeMap<String, usize>,
    pub collapsed_delta_vs_baseline: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StratumCountRow {
    pub stratum: String,
    pub total: usize,
    pub live: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExperimentAReport {
    pub stages: Vec<StructuralStageRow>,
    pub strata: Vec<StratumCountRow>,
    pub taxonomy_counts: Vec<StratumCountRow>,
    pub overlay_body_diffs: usize,
    pub overlays_preserve_closure: bool,
    pub fts_count_matches_records: bool,
    pub sql_rust_atlas_cli_parity: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct SentinelCheckRow {
    pub id: String,
    pub record_kind: String,
    pub expected_live: bool,
    pub active_hit_rank: Option<usize>,
    pub historical_hit_rank: Option<usize>,
    pub withdrawal_dispositions: Vec<String>,
    pub historical_mentions: Vec<String>,
    pub active_mentions: Vec<String>,
    pub mentioning_distinguished: bool,
    pub successor_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExperimentBReport {
    pub original_id_count: usize,
    pub historical_rank1_hits: usize,
    pub live_original_count: usize,
    pub active_live_rank1_hits: usize,
    pub withdrawn_returned_active: usize,
    pub withdrawn_with_successor_nav: usize,
    pub scoped_only_in_successor_nav: usize,
    pub nonexistent_or_collapsed_in_successor_nav: usize,
    pub total_withdrawn_checked: usize,
    pub sentinels: Vec<SentinelCheckRow>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RetrievalAggregateRow {
    pub arm: String,
    pub n_queries: usize,
    pub n_neg_queries: usize,
    pub mean_ndcg5: f64,
    pub mean_mrr: f64,
    pub mean_sufficient_recall5: f64,
    pub total_obsolete_hits5: usize,
    pub mean_scoped_negative_recall5: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct RetrievalIntentDeltaRow {
    pub intent: String,
    pub baseline_obsolete_hits5: usize,
    pub curated_obsolete_hits5: usize,
    pub baseline_ndcg5: f64,
    pub curated_ndcg5: f64,
    pub baseline_suff_recall5: f64,
    pub curated_suff_recall5: f64,
    pub baseline_neg_recall5: Option<f64>,
    pub curated_neg_recall5: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BootstrapCiRow {
    pub metric: String,
    pub delta_mean: f64,
    pub ci95_low: f64,
    pub ci95_high: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct QueryTraceRow {
    pub intent: String,
    pub query: String,
    pub baseline_active_top10: Vec<String>,
    pub baseline_historical_top10: Vec<String>,
    pub curated_active_top10: Vec<String>,
    pub curated_historical_top10: Vec<String>,
    pub matched_suff_active: Vec<String>,
    pub matched_neg_active: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExperimentCReport {
    pub arms: Vec<RetrievalAggregateRow>,
    pub negative_intents_passing: usize,
    pub negative_intents_total: usize,
    pub gate_passed: bool,
    pub bootstrap_2000_ci: Vec<BootstrapCiRow>,
    pub per_intent: Vec<RetrievalIntentDeltaRow>,
    pub query_traces: Vec<QueryTraceRow>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FactorialCellRow {
    pub arm: String,
    pub filter_before_limit: bool,
    pub uses_curated_bodies: bool,
    pub mean_suff_recall5: f64,
    pub obsolete_hits5: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExperimentDReport {
    pub factorial_cells: Vec<FactorialCellRow>,
    pub conjunctive_factorial_cells: Vec<FactorialCellRow>,
    pub controlled_body_cells: Vec<FactorialCellRow>,
    pub conjunctive_controlled_body_cells: Vec<FactorialCellRow>,
    pub shared_active_ids: usize,
    pub removed_baseline_active_ids: usize,
    pub added_curated_active_ids: usize,
    pub changed_overlay_bodies: usize,
    pub synthetic_250_suppressed_live_found: bool,
    pub synthetic_250_suppressed_count: usize,
    pub an_x28_null_rendered_na: bool,
    pub an_x04_ci_cleared_na: bool,
    pub c002_confirmed_live_hits: usize,
    pub historical_c002_preserved: bool,
    pub an_x17_control_arm: String,
    pub an_x30_control_arm: String,
    pub an_x21_parity_free_of_2116: bool,
    pub query_4096_mib_live_obsolete_hits: usize,
    pub query_no_impl_live_obsolete_hits: usize,
    pub full_corpus_docs: usize,
    pub active_corpus_docs: usize,
    pub baseline_active_corpus_docs: usize,
    pub full_corpus_avg_tokens: f64,
    pub active_corpus_avg_tokens: f64,
    pub baseline_active_corpus_avg_tokens: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiamondCutRow {
    pub target_id: String,
    pub description: String,
    pub cut_a_live: bool,
    pub cut_b_live: bool,
    pub cut_both_live: bool,
    pub shared_root_live: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SliceAblationRow {
    pub slice: String,
    pub seeds_count: usize,
    pub direct_loss: usize,
    pub newly_collapsed_non_edge: usize,
    pub newly_collapsed_edges: usize,
    pub lost_decisions: Vec<String>,
    pub hedged_survivors: Vec<String>,
    pub lineage_records_intact: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProvenanceCompletenessRow {
    pub total_attempts: usize,
    pub total_metric_cells: usize,
    pub baseline_attempts_match: bool,
    pub baseline_cells_match: bool,
    pub appended_attempts_pinned: bool,
    pub missing_full_git_sha: usize,
    pub missing_full_input_sha256: usize,
    pub missing_full_evaluator_sha256: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExperimentEReport {
    pub kahn_oracle_agreement_all_cuts: bool,
    pub monotonicity_verified: bool,
    pub idempotence_verified: bool,
    pub single_cuts_checked: usize,
    pub x32_survives_f169: bool,
    pub x32_survives_f173: bool,
    pub x32_survives_both_findings: bool,
    pub x32_collapses_on_v_x32_results: bool,
    pub diamond_cuts: Vec<DiamondCutRow>,
    pub top_single_premise_spofs: Vec<leonardo_verify::kb_ablation::PremiseAblationRow>,
    pub study_ablations: Vec<SliceAblationRow>,
    pub shard_ablations: Vec<SliceAblationRow>,
    pub epoch_ablations: Vec<SliceAblationRow>,
    pub provenance_completeness: ProvenanceCompletenessRow,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExperimentFReport {
    pub sql_rust_barrier_64_match: bool,
    pub sql_cascade_4200_over_4096_match: bool,
    pub sql_support_cycle_rejected: bool,
    pub sql_lineage_cycle_rejected: bool,
    pub sql_sup_sg_update_cycle_rejected: bool,
    pub sql_deferred_fk_cycle_rejected: bool,
    pub sql_newline_id_rejected: bool,
    pub sql_null_id_rejected: bool,
    pub absent_successor_source_excluded: bool,
    pub direct_write_test04_cli_atlas_parity: bool,
    pub direct_write_f168_rollback_ok: bool,
    pub shuffled_insertion_match: bool,
    pub prerequisites_total: usize,
    pub backward_prerequisites_in_order: usize,
    pub study_plan_rows: usize,
    pub bounded_proof_count: usize,
    pub obsidian_false_wikilinks: usize,
}
