//! Deterministic Markdown renderer for `xtask kb-audit`.

use std::fmt::Write as _;

use super::report::AuditReport;

/// Renders the complete deterministic Study X-40 KB audit Markdown report.
pub fn render_markdown(r: &AuditReport) -> String {
    let mut s = String::new();
    s.push_str("# Study X-40 Knowledge DB Epistemic Curation & Ablation Audit (`xtask kb-audit`)\n\n");
    let _ = writeln!(
        s,
        "- **Review Date:** `{}` | **SQLite:** `{}` | **Baseline Commit:** `{}` | **Source Commit:** `{}`",
        r.review_date, r.sqlite_version, r.baseline_git_commit, r.source_git_commit
    );
    let _ = writeln!(
        s,
        "- **Baseline DB SHA-256:** `{}` | **Curated Logical DB SHA-256:** `{}`",
        r.baseline_db_sha256, r.curated_db_logical_sha256
    );
    let _ = writeln!(
        s,
        "- **KB Inputs SHA-256:** `{}` | **Code SHA-256:** `{}` | **Judgments SHA-256:** `{}`",
        r.inputs_sha256, r.code_sha256, r.judgments_sha256
    );
    let _ = writeln!(
        s,
        "- **All Gates Passed:** `{}` (`sql_rust_parity={}`, `cli_atlas_id_and_brief_count_parity={}`, `retrieval_gate={}`, `exact_id_gate={}`, `overlays_ok={}`, `exp_e_ok={}`, `zero_orphan_sources={}`, `zero_unresolved_review={}`, `x32_repaired={}`, `diamonds_ok={}`, `sql_cycles_rejected={}`, `newline_ids_rejected={}`, `null_and_blank_ids_rejected={}`, `sql_gt_4096_passes={}`, `f168_rollback_ok={}`)\n",
        r.gates.all_passed,
        r.gates.sql_rust_closure_parity,
        r.gates.cli_atlas_sql_parity,
        r.gates.retrieval_gate_passed,
        r.gates.exact_id_and_successor_gate,
        r.gates.active_overlays_consistent,
        r.gates.exp_e_oracle_and_provenance_ok,
        r.gates.zero_orphan_sources,
        r.gates.zero_unresolved_needs_review,
        r.gates.x32_diamond_bug_repaired,
        r.gates.diamond_and_shared_root_cuts_ok,
        r.gates.sql_direct_write_cycles_rejected,
        r.gates.sql_newline_ids_rejected,
        r.gates.sql_null_ids_rejected,
        r.gates.sql_cascade_over_4096_passes,
        r.gates.direct_write_f168_rollback_ok
    );

    s.push_str("## Experiment A — 9-Stage Structural Ablation Ladder\n\n");
    let _ = writeln!(
        s,
        "- Overlay body diffs (`search != historical_search`): `{}` | Overlays preserve closure (`Stage 8 == Stage 9`): `{}` | FTS count parity: `{}`.\n",
        r.experiment_a.overlay_body_diffs,
        r.experiment_a.overlays_preserve_closure,
        r.experiment_a.fts_count_matches_records
    );
    s.push_str("| Stage | Total | Live | Collapsed | Collapsed Ordinary Edges | Delta vs Baseline |\n| --- | ---: | ---: | ---: | ---: | ---: |\n");
    for st in &r.experiment_a.stages {
        let _ = writeln!(
            s,
            "| `{}` | {} | {} | {} | {} | {} |",
            st.stage, st.total_records, st.live_records, st.collapsed_records, st.collapsed_ordinary_edges, st.collapsed_delta_vs_baseline.len()
        );
    }

    s.push_str("\n### Epistemic Strata (`epistemic_strata`)\n\n| Stratum | Total | Live |\n| --- | ---: | ---: |\n");
    for st in &r.experiment_a.strata {
        let _ = writeln!(s, "| `{}` | {} | {} |", st.stratum, st.total, st.live);
    }

    s.push_str("\n## Experiment B & D — Exact-ID, Sentinels, 2x2 Factorials & Corpus Stats\n\n");
    let _ = writeln!(
        s,
        "- Original IDs (`{}`): historical rank-1 `{}/{}`, live rank-1 `{}/{}`, withdrawn active leaks `{}`, live withdrawing successor nav `{}/{}`, `scoped_only` leaks `{}`, nonexistent/collapsed nav `{}`.",
        r.experiment_b.original_id_count, r.experiment_b.historical_rank1_hits, r.experiment_b.original_id_count,
        r.experiment_b.active_live_rank1_hits, r.experiment_b.live_original_count, r.experiment_b.withdrawn_returned_active,
        r.experiment_b.withdrawn_with_successor_nav, r.experiment_b.total_withdrawn_checked, r.experiment_b.scoped_only_in_successor_nav,
        r.experiment_b.nonexistent_or_collapsed_in_successor_nav
    );
    let _ = writeln!(
        s,
        "- Sentinels verified (`{}`): `F-168`, `F-169`, `F-173`, `C-002`, `C-006`, `V-D-WEIGHTS-READOUT` all passed=`{}`.",
        r.experiment_b.sentinels.len(),
        r.experiment_b.sentinels.iter().all(|x| x.mentioning_distinguished)
    );
    let _ = writeln!(
        s,
        "- Active-ID shift (`baseline 895` vs `curated 880`): shared `{}`, removed `{}`, added `{}`, changed overlay bodies `{}`.",
        r.experiment_d.shared_active_ids, r.experiment_d.removed_baseline_active_ids,
        r.experiment_d.added_curated_active_ids, r.experiment_d.changed_overlay_bodies
    );
    let _ = writeln!(
        s,
        "- Stress & integrity: `>200` withdrawn (`live_found={}`, `suppressed_count={}`), `AN-X28 n/a={}`, `AN-X04 CI n/a={}`, `\"C-002 confirmed\" live={}` (`hist_preserved={}`), `X-17 control={}`, `X-30 control={}`, `X-21 free of 2.116={}`, `\"4096 MiB\" obsolete_live={}`, `\"No implementation\" obsolete_live={}`.",
        r.experiment_d.synthetic_250_suppressed_live_found, r.experiment_d.synthetic_250_suppressed_count,
        r.experiment_d.an_x28_null_rendered_na, r.experiment_d.an_x04_ci_cleared_na,
        r.experiment_d.c002_confirmed_live_hits, r.experiment_d.historical_c002_preserved,
        r.experiment_d.an_x17_control_arm, r.experiment_d.an_x30_control_arm, r.experiment_d.an_x21_parity_free_of_2116,
        r.experiment_d.query_4096_mib_live_obsolete_hits, r.experiment_d.query_no_impl_live_obsolete_hits
    );
    let _ = writeln!(
        s,
        "- Corpus stats: curated full `docs={}` (avg tokens `{:.1}`), curated active `docs={}` (avg tokens `{:.1}`), baseline active `docs={}` (avg tokens `{:.1}`).\n",
        r.experiment_d.full_corpus_docs, r.experiment_d.full_corpus_avg_tokens,
        r.experiment_d.active_corpus_docs, r.experiment_d.active_corpus_avg_tokens,
        r.experiment_d.baseline_active_corpus_docs, r.experiment_d.baseline_active_corpus_avg_tokens
    );

    s.push_str("| Full Curation 2x2 Arm | Filter Before LIMIT | Curated Bodies | Mean Suff Recall@5 | Obsolete Hits@5 |\n| --- | --- | --- | ---: | ---: |\n");
    for c in &r.experiment_d.factorial_cells {
        let _ = writeln!(s, "| `{}` | `{}` | `{}` | {:.4} | {} |", c.arm, c.filter_before_limit, c.uses_curated_bodies, c.mean_suff_recall5, c.obsolete_hits5);
    }

    s.push_str("\n| Controlled Fixed-Corpus 2x2 (1032 docs / 880 active fixed) | Filter Before LIMIT | Overlay Bodies | Mean Suff Recall@5 | Obsolete Hits@5 |\n| --- | --- | --- | ---: | ---: |\n");
    for c in &r.experiment_d.controlled_body_cells {
        let _ = writeln!(s, "| `{}` | `{}` | `{}` | {:.4} | {} |", c.arm, c.filter_before_limit, c.uses_curated_bodies, c.mean_suff_recall5, c.obsolete_hits5);
    }

    s.push_str("\n## Experiment C — 36-Query Retrieval Ablation Across 4 Arms (`12 Intents`, `10` Negative-Control Intents)\n\n");
    let _ = writeln!(
        s,
        "- Negative-control intents passing (`>0` witness in top 5): `{}/{}` | Retrieval gate passed: `{}`.\n",
        r.experiment_c.negative_intents_passing, r.experiment_c.negative_intents_total, r.experiment_c.gate_passed
    );
    s.push_str("| Arm | n | neg_n | Mean nDCG@5 | Mean MRR | Suff Recall@5 | Obsolete Hits@5 | Scoped Neg Recall@5 |\n| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |\n");
    for arm in &r.experiment_c.arms {
        let _ = writeln!(s, "| `{}` | {} | {} | {:.4} | {:.4} | {:.4} | {} | {:.4} |", arm.arm, arm.n_queries, arm.n_neg_queries, arm.mean_ndcg5, arm.mean_mrr, arm.mean_sufficient_recall5, arm.total_obsolete_hits5, arm.mean_scoped_negative_recall5);
    }

    s.push_str("\n### Paired Cluster-Bootstrap 95% CIs (`curated_active - baseline_active`, `2000` Resamples)\n\n| Metric | Mean Delta | CI95 Low | CI95 High |\n| --- | ---: | ---: | ---: |\n");
    for ci in &r.experiment_c.bootstrap_2000_ci {
        let _ = writeln!(s, "| `{}` | {:+.4} | {:+.4} | {:+.4} |", ci.metric, ci.delta_mean, ci.ci95_low, ci.ci95_high);
    }

    s.push_str("\n### Per-Intent Retrieval Breakdown\n\n| Intent | Base Obs | Cur Obs | Base Suff | Cur Suff | Base Neg | Cur Neg |\n| --- | ---: | ---: | ---: | ---: | ---: | ---: |\n");
    for pi in &r.experiment_c.per_intent {
        let bn = pi.baseline_neg_recall5.map_or_else(|| "n/a".into(), |v| format!("{v:.4}"));
        let cn = pi.curated_neg_recall5.map_or_else(|| "n/a".into(), |v| format!("{v:.4}"));
        let _ = writeln!(s, "| `{}` | {} | {} | {:.4} | {:.4} | {} | {} |", pi.intent, pi.baseline_obsolete_hits5, pi.curated_obsolete_hits5, pi.baseline_suff_recall5, pi.curated_suff_recall5, bn, cn);
    }

    s.push_str("\n## Experiment E — Counterfactual Support, Shards, Epochs, & Provenance\n\n");
    let _ = writeln!(
        s,
        "- Oracle/algebra checks: Kahn parity (`{}` single cuts) `{}` | Monotonicity `{}` | Idempotence `{}`.",
        r.experiment_e.single_cuts_checked, r.experiment_e.kahn_oracle_agreement_all_cuts, r.experiment_e.monotonicity_verified, r.experiment_e.idempotence_verified
    );
    let _ = writeln!(
        s,
        "- **`AN-X32-VIDEO-TRANSFER` Repair Gate:** survives `-F-169`=`{}`, `-F-173`=`{}`, `-{{F-169,F-173}}`=`{}`, collapses on `-V-X32-RESULTS`=`{}`.",
        r.experiment_e.x32_survives_f169, r.experiment_e.x32_survives_f173, r.experiment_e.x32_survives_both_findings, r.experiment_e.x32_collapses_on_v_x32_results
    );
    let _ = writeln!(
        s,
        "- **Attempts & Cells Provenance (`{}` attempts, `{}` cells):** `baseline_attempts_match={}`, `baseline_cells_match={}`, `appended_attempts_pinned={}` | missing 40-hex `git_sha`=`{}`, missing 64-hex `input_sha256`=`{}`, missing 64-hex `evaluator_sha256`=`{}` (preserved verbatim).\n",
        r.experiment_e.provenance_completeness.total_attempts, r.experiment_e.provenance_completeness.total_metric_cells,
        r.experiment_e.provenance_completeness.baseline_attempts_match, r.experiment_e.provenance_completeness.baseline_cells_match, r.experiment_e.provenance_completeness.appended_attempts_pinned,
        r.experiment_e.provenance_completeness.missing_full_git_sha, r.experiment_e.provenance_completeness.missing_full_input_sha256, r.experiment_e.provenance_completeness.missing_full_evaluator_sha256
    );

    s.push_str("### Narrow Diamonds & Shared-Root Cuts\n\n| Target | Cut A | Cut B | Both Cut | Shared Root |\n| --- | --- | --- | --- | --- |\n");
    for d in &r.experiment_e.diamond_cuts {
        let sr = d.shared_root_live.map_or_else(|| "n/a".into(), |v| v.to_string());
        let _ = writeln!(s, "| `{}` | `{}` | `{}` | `{}` | `{}` |", d.target_id, d.cut_a_live, d.cut_b_live, d.cut_both_live, sr);
    }

    s.push_str("\n### Shard & Epoch Ablations (Lineage Intact)\n\n| Slice | Seeds | Direct Loss | Collapsed Non-Edge | Collapsed Edges | Lost Decisions | Hedged Survivors | Lineage Intact |\n| --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |\n");
    for row in r.experiment_e.shard_ablations.iter().chain(r.experiment_e.epoch_ablations.iter()) {
        let _ = writeln!(s, "| `{}` | {} | {} | {} | {} | {} | {} | `{}` |", row.slice, row.seeds_count, row.direct_loss, row.newly_collapsed_non_edge, row.newly_collapsed_edges, row.lost_decisions.len(), row.hedged_survivors.len(), row.lineage_records_intact);
    }

    s.push_str("\n## Experiment F — Direct-Write Triggers, `>4,096` Cascade, & Consumer Replay\n\n");
    let _ = writeln!(s, "- 64-barrier match: `{}` | `4,200`-barrier (`>4,096`) SQL vs Rust match: `{}` | Shuffled parity: `{}`", r.experiment_f.sql_rust_barrier_64_match, r.experiment_f.sql_cascade_4200_over_4096_match, r.experiment_f.shuffled_insertion_match);
    let _ = writeln!(s, "- Direct-write constraints rejected: support+edge=`{}`, lineage=`{}`, sup_sg_update=`{}`, deferred_fk=`{}`, newline_id=`{}`, null_and_blank_id=`{}`, absent_successor_excluded=`{}` | `test_04` SQL/Rust+CLI `atlas` ID-set & `brief` count/review parity: `{}` | `F-168` rollback check: `{}`", r.experiment_f.sql_support_cycle_rejected, r.experiment_f.sql_lineage_cycle_rejected, r.experiment_f.sql_sup_sg_update_cycle_rejected, r.experiment_f.sql_deferred_fk_cycle_rejected, r.experiment_f.sql_newline_id_rejected, r.experiment_f.sql_null_id_rejected, r.experiment_f.absent_successor_source_excluded, r.experiment_f.direct_write_test04_cli_atlas_parity, r.experiment_f.direct_write_f168_rollback_ok);
    let _ = writeln!(s, "- Prerequisites (`{}` edges, backward=`{}`) | Study plan: `{}` | `bounded_proof`: `{}` | Obsidian false wikilinks: `{}`.", r.experiment_f.prerequisites_total, r.experiment_f.backward_prerequisites_in_order, r.experiment_f.study_plan_rows, r.experiment_f.bounded_proof_count, r.experiment_f.obsidian_false_wikilinks);
    s
}
