# Study X-40 Knowledge DB Epistemic Curation & Ablation Audit (`xtask kb-audit`)

- **Review Date:** `2026-11-25` | **SQLite:** `3.54.1` | **Baseline DB SHA-256:** `ca771511290500233d943727f5a36b50251c549417615ac00403b34824733d76`
- **KB Inputs SHA-256:** `281ade78de8e1a7548cc75c4e7d607bfd9e0031f4681ae937513ae46dd736b27` | **Code SHA-256:** `24e4188ee0cf24ee61b5a1b78c50edf04b82a4be831b06c9b6872116bfa81120` | **Judgments SHA-256:** `9a9d743a14335d36dfb15cbd53e7a89cbd503d877e072e2bd63eeef3ad74282d`
- **All Gates Passed:** `true` (`sql_rust_parity=true`, `cli_atlas_sql_parity=true`, `retrieval_gate=true`, `exact_id_gate=true`, `zero_orphan_sources=true`, `zero_unresolved_review=true`, `x32_repaired=true`, `sql_cycles_rejected=true`, `sql_gt_4096_passes=true`, `f168_rollback_ok=true`)

## Experiment A — 9-Stage Structural Ablation Ladder

| Stage | Total | Live | Collapsed | Collapsed Ordinary Edges | Delta vs Baseline |
| --- | ---: | ---: | ---: | ---: | ---: |
| `1_baseline_stored_compat` | 914 | 895 | 19 | 0 | 0 |
| `2_ordering_only` | 914 | 895 | 19 | 0 | 0 |
| `3_direct_dispositions_only` | 914 | 843 | 71 | 0 | 52 |
| `4_exact_closure_only` | 914 | 895 | 19 | 0 | 0 |
| `5_endpoint_closure_only` | 914 | 893 | 21 | 2 | 2 |
| `6_section1_52_plus_endpoints` | 914 | 763 | 151 | 80 | 132 |
| `7_corrected_support_only` | 914 | 893 | 21 | 2 | 2 |
| `8_search_body_overlays_only` | 914 | 895 | 19 | 0 | 0 |
| `9_curated_final_state` | 1032 | 880 | 152 | 80 | 133 |

### Epistemic Strata (`epistemic_strata`)

| Stratum | Total | Live |
| --- | ---: | ---: |
| `active_reference` | 314 | 314 |
| `active_relation_or_lineage` | 250 | 250 |
| `measured_finding` | 186 | 186 |
| `historical_withdrawn` | 152 | 0 |
| `design_vocabulary` | 34 | 34 |
| `negative_constraint` | 27 | 27 |
| `scoped_empirical` | 22 | 22 |
| `current_policy` | 12 | 12 |
| `risk_register` | 12 | 12 |
| `promoted_capability` | 10 | 10 |
| `bounded_proof` | 7 | 7 |
| `open_hypothesis` | 6 | 6 |

## Experiment B & D — Exact-ID, Successors, 2x2 Search Factorial & Corpus Stats

- Original IDs (`914`): historical rank-1 `914/914`, live rank-1 `763/763`, withdrawn active leaks `0`, successor-navigated withdrawals `52/52`.
- Stress & integrity: `>200` withdrawn (`live_found=true`, `suppressed_count=250`), `AN-X28 n/a=true`, `AN-X04 CI n/a=true`, `"C-002 confirmed" live=0`, `"4096 MiB" obsolete_live=0`, `"No implementation" obsolete_live=0`.
- Corpus stats: curated full `docs=1032` (avg tokens `42.2`), curated active `docs=880` (avg tokens `45.3`), baseline active `docs=895` (avg tokens `42.0`).

| 2x2 Factorial Arm | Filter Before LIMIT | Curated Bodies | Mean Suff Recall@5 | Obsolete Hits@5 |
| --- | --- | --- | ---: | ---: |
| `baseline_after_limit200` | `false` | `false` | 0.2778 | 7 |
| `baseline_before_limit` | `true` | `false` | 0.4444 | 14 |
| `curated_after_limit200` | `false` | `true` | 0.5000 | 0 |
| `curated_before_limit` | `true` | `true` | 0.6667 | 0 |

## Experiment C — 36-Query Retrieval Ablation Across 4 Arms (`12 Intents`, `10` Negative-Control Intents)

- Negative-control intents passing (`>0` witness in top 5): `10/10` | Retrieval gate passed: `true`.

| Arm | n | neg_n | Mean nDCG@5 | Mean MRR | Suff Recall@5 | Obsolete Hits@5 | Scoped Neg Recall@5 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `baseline_active` | 36 | 30 | 0.2062 | 0.3311 | 0.4444 | 14 | 0.4000 |
| `baseline_historical` | 36 | 30 | 0.2040 | 0.3240 | 0.4444 | 26 | 0.4000 |
| `curated_active` | 36 | 30 | 0.3297 | 0.4889 | 0.6667 | 0 | 0.6000 |
| `curated_historical` | 36 | 30 | 0.2885 | 0.4225 | 0.6111 | 24 | 0.6000 |

### Paired Cluster-Bootstrap 95% CIs (`curated_active - baseline_active`, `2000` Resamples)

| Metric | Mean Delta | CI95 Low | CI95 High |
| --- | ---: | ---: | ---: |
| `ndcg5_delta` | +0.1235 | +0.0831 | +0.1704 |
| `suff_recall5_delta` | +0.2222 | +0.1111 | +0.3333 |
| `obsolete_hits5_delta` | -1.1667 | -2.0000 | -0.4167 |
| `scoped_neg_recall5_delta` | +0.2000 | +0.1000 | +0.3000 |

### Per-Intent Retrieval Breakdown

| Intent | Base Obs | Cur Obs | Base Suff | Cur Suff | Base Neg | Cur Neg |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `current_gpu_cap` | 4 | 0 | 0.0000 | 0.6667 | n/a | n/a |
| `old_driver_refusal` | 1 | 0 | 0.6667 | 0.6667 | 0.6667 | 0.6667 |
| `backend_choice` | 4 | 0 | 0.6667 | 1.0000 | n/a | n/a |
| `planner_deficit` | 2 | 0 | 0.3333 | 0.6667 | 0.3333 | 0.6667 |
| `masked_equal_deadline` | 1 | 0 | 0.6667 | 0.6667 | 0.6667 | 0.6667 |
| `x06_learned_energy` | 0 | 0 | 0.3333 | 0.3333 | 0.0000 | 0.3333 |
| `x13_integration_gate` | 1 | 0 | 0.3333 | 0.6667 | 0.3333 | 0.6667 |
| `x14_retrieval_evidence` | 1 | 0 | 0.6667 | 0.6667 | 0.6667 | 0.6667 |
| `x29_invalid_memory` | 0 | 0 | 0.3333 | 0.6667 | 0.3333 | 0.6667 |
| `x30_placement_comparator` | 0 | 0 | 0.6667 | 0.6667 | 0.6667 | 0.6667 |
| `x32_semantic_support` | 0 | 0 | 0.3333 | 0.6667 | 0.3333 | 0.6667 |
| `x39_x41_charter` | 0 | 0 | 0.3333 | 0.6667 | 0.0000 | 0.3333 |

## Experiment E — Counterfactual Support, Shards, Epochs, & Provenance

- Oracle/algebra checks: Kahn parity (`123` single cuts) `true` | Monotonicity `true` | Idempotence `true`.
- **`AN-X32-VIDEO-TRANSFER` Repair Gate:** survives `-F-169`=`true`, `-F-173`=`true`, `-{F-169,F-173}`=`true`, collapses on `-V-X32-RESULTS`=`true`.
- **Attempts Provenance (`83` total):** missing 40-hex `git_sha`=`19`, missing 64-hex `input_sha256`=`5`, missing 64-hex `evaluator_sha256`=`7` (preserved verbatim).

### Narrow Diamonds & Shared-Root Cuts

| Target | Cut A | Cut B | Both Cut | Shared Root |
| --- | --- | --- | --- | --- |
| `F-185` | `true` | `true` | `false` | `n/a` |
| `AN-X21-SCORER-REPLAY` | `true` | `true` | `false` | `n/a` |
| `C-012` | `true` | `true` | `false` | `n/a` |
| `AN-X36-GNN-GATE-CLOSURE` | `false` | `false` | `false` | `false` |

### Shard & Epoch Ablations (Lineage Intact)

| Slice | Seeds | Direct Loss | Collapsed Non-Edge | Collapsed Edges | Lost Decisions | Hedged Survivors | Lineage Intact |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| `knowledge/records/epoch1_backfill.json` | 37 | 34 | 0 | 0 | 0 | 0 | `true` |
| `knowledge/records/wave1_x33_x34_x36.json` | 4 | 4 | 0 | 0 | 0 | 0 | `true` |
| `knowledge/records/wave2_x35.json` | 5 | 2 | 0 | 0 | 0 | 0 | `true` |
| `knowledge/records/wave3_x37_x38.json` | 10 | 7 | 0 | 0 | 0 | 0 | `true` |
| `knowledge/records/wave4_x39.json` | 7 | 7 | 1 | 0 | 1 | 0 | `true` |
| `knowledge/records/wave5_x40.json` | 3 | 3 | 0 | 0 | 0 | 0 | `true` |
| `knowledge/records/wave5_kb_curation.json` | 10 | 9 | 0 | 0 | 0 | 0 | `true` |
| `epoch_1_infra_world` | 9 | 9 | 0 | 0 | 0 | 0 | `true` |
| `epoch_2_falsifications` | 22 | 21 | 5 | 0 | 1 | 0 | `true` |
| `epoch_3_composition_atlas` | 26 | 26 | 0 | 0 | 0 | 0 | `true` |
| `epoch_4_assurance_audits` | 77 | 73 | 2 | 0 | 1 | 0 | `true` |
| `epoch_5_leonardo_scale` | 61 | 54 | 4 | 0 | 1 | 0 | `true` |
| `epoch_6_unsettled_gates` | 3 | 3 | 0 | 0 | 0 | 0 | `true` |

## Experiment F — Direct-Write Triggers, `>4,096` Cascade, & Consumer Replay

- 64-barrier match: `true` | `4,200`-barrier (`>4,096`) SQL vs Rust match: `true` | Shuffled parity: `true`
- Direct-write triggers reject cycles: support+edge=`true`, lineage=`true` | `test_04` SQL/CLI/Atlas parity: `true` | `F-168` rollback check: `true`
- Prerequisites (`54` edges, backward=`0`) | Study plan: `41` | `bounded_proof`: `7` | Obsidian false wikilinks: `0`.
