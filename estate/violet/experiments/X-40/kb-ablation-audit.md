# Study X-40 Knowledge DB Epistemic Curation & Ablation Audit (`xtask kb-audit`)

- **Review Date:** `2026-11-25` | **SQLite:** `3.54.1` | **Baseline Commit:** `442bd0258dda0c5ffdb96ea263705ec8b80e5ce5` | **Source Commit:** `542159e86d6a247a0d5cf951c2892c38e12bdf7f`
- **Baseline DB SHA-256:** `ca771511290500233d943727f5a36b50251c549417615ac00403b34824733d76` | **Curated Logical DB SHA-256:** `85a69bb6af6fa929b40ef1d9a269db75c4e59f6bf64d3df93a3e0a807403d1f6`
- **KB Inputs SHA-256:** `d7ed763698c085e1569d75cab40643b8fdeca69b1b5aad0a81f072b15a8a39d5` | **Code SHA-256:** `611c680c19dc6b006b89a196e30a4e36f233970b7ede5eab0f16ca3924fe2ca3` | **Judgments SHA-256:** `3bdaacdc32bdb23961af73f9d8b36ac642d6a582ddb61a0ab42b21e5893e44f6`
- **All Gates Passed:** `true` (`sql_rust_parity=true`, `cli_atlas_id_and_brief_count_parity=true`, `retrieval_gate=true`, `exact_id_gate=true`, `overlays_ok=true`, `exp_e_ok=true`, `zero_orphan_sources=true`, `zero_unresolved_review=true`, `x32_repaired=true`, `diamonds_ok=true`, `sql_cycles_rejected=true`, `newline_ids_rejected=true`, `null_and_blank_ids_rejected=true`, `sql_gt_4096_passes=true`, `f168_rollback_ok=true`)

## Experiment A — 9-Stage Structural Ablation Ladder

- Overlay body diffs (`search != historical_search`): `36` | Overlays preserve closure (`Stage 8 == Stage 9`): `true` | FTS count parity: `true`.

| Stage | Total | Live | Collapsed | Collapsed Ordinary Edges | Delta vs Baseline |
| --- | ---: | ---: | ---: | ---: | ---: |
| `1_baseline_stored_compat` | 914 | 895 | 19 | 0 | 0 |
| `2_ordering_only` | 914 | 895 | 19 | 0 | 0 |
| `3_direct_dispositions_only` | 914 | 843 | 71 | 0 | 52 |
| `4_exact_closure_only` | 914 | 895 | 19 | 0 | 0 |
| `5_endpoint_closure_only` | 914 | 893 | 21 | 2 | 2 |
| `6_section1_52_plus_endpoints` | 914 | 763 | 151 | 80 | 132 |
| `7_corrected_support_only` | 914 | 893 | 21 | 2 | 2 |
| `8_curated_graph_raw_bodies` | 1032 | 880 | 152 | 80 | 133 |
| `9_curated_final_with_overlays` | 1032 | 880 | 152 | 80 | 133 |

### Epistemic Strata (`epistemic_strata`)

| Stratum | Total | Live |
| --- | ---: | ---: |
| `active_reference` | 314 | 314 |
| `active_relation_or_lineage` | 250 | 250 |
| `measured_finding` | 186 | 186 |
| `historical_withdrawn` | 152 | 0 |
| `design_vocabulary` | 34 | 34 |
| `negative_constraint` | 27 | 27 |
| `scoped_empirical` | 21 | 21 |
| `current_policy` | 12 | 12 |
| `risk_register` | 12 | 12 |
| `promoted_capability` | 11 | 11 |
| `bounded_proof` | 7 | 7 |
| `open_hypothesis` | 6 | 6 |

## Experiment B & D — Exact-ID, Sentinels, 2x2 Factorials & Corpus Stats

- Original IDs (`914`): historical rank-1 `914/914`, live rank-1 `763/763`, withdrawn active leaks `0`, live withdrawing successor nav `52/52`, `scoped_only` leaks `0`, nonexistent/collapsed nav `0`.
- Sentinels verified (`6`): `F-168`, `F-169`, `F-173`, `C-002`, `C-006`, `V-D-WEIGHTS-READOUT` all passed=`true`.
- Active-ID shift (`baseline 895` vs `curated 880`): shared `763`, removed `132`, added `117`, changed overlay bodies `36`.
- Stress & integrity: `>200` withdrawn (`live_found=true`, `suppressed_count=250`), `AN-X28 n/a=true`, `AN-X04 CI n/a=true`, `"C-002 confirmed" live=0` (`hist_preserved=true`), `X-17 control=sparse_16_probe`, `X-30 control=fixed_pixel_geometry`, `X-21 free of 2.116=true`, `"4096 MiB" obsolete_live=0`, `"No implementation" obsolete_live=0`.
- Corpus stats: curated full `docs=1032` (avg tokens `42.4`), curated active `docs=880` (avg tokens `45.4`), baseline active `docs=895` (avg tokens `42.0`).

| Full Curation 2x2 Arm | Filter Before LIMIT | Curated Bodies | Mean Suff Recall@5 | Obsolete Hits@5 |
| --- | --- | --- | ---: | ---: |
| `baseline_after_limit200` | `false` | `false` | 0.4167 | 14 |
| `baseline_before_limit` | `true` | `false` | 0.4167 | 14 |
| `curated_after_limit200` | `false` | `true` | 0.6667 | 0 |
| `curated_before_limit` | `true` | `true` | 0.6667 | 0 |

| Controlled Fixed-Corpus 2x2 (1032 docs / 880 active fixed) | Filter Before LIMIT | Overlay Bodies | Mean Suff Recall@5 | Obsolete Hits@5 |
| --- | --- | --- | ---: | ---: |
| `curated_raw_bodies_after_limit200` | `false` | `false` | 0.5833 | 0 |
| `curated_raw_bodies_before_limit` | `true` | `false` | 0.5833 | 0 |
| `curated_effective_bodies_after_limit200` | `false` | `true` | 0.6667 | 0 |
| `curated_effective_bodies_before_limit` | `true` | `true` | 0.6667 | 0 |

## Experiment C — 36-Query Retrieval Ablation Across 4 Arms (`12 Intents`, `10` Negative-Control Intents)

- Negative-control intents passing (`>0` witness in top 5): `10/10` | Retrieval gate passed: `true`.

| Arm | n | neg_n | Mean nDCG@5 | Mean MRR | Suff Recall@5 | Obsolete Hits@5 | Scoped Neg Recall@5 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `baseline_active` | 36 | 30 | 0.2004 | 0.3242 | 0.4167 | 14 | 0.3333 |
| `baseline_historical` | 36 | 30 | 0.1983 | 0.3170 | 0.4167 | 26 | 0.3333 |
| `curated_active` | 36 | 30 | 0.3204 | 0.4875 | 0.6667 | 0 | 0.5667 |
| `curated_historical` | 36 | 30 | 0.2183 | 0.3498 | 0.5278 | 24 | 0.4000 |

### Paired Cluster-Bootstrap 95% CIs (`curated_active - baseline_active`, `2000` Resamples)

| Metric | Mean Delta | CI95 Low | CI95 High |
| --- | ---: | ---: | ---: |
| `ndcg5_delta` | +0.1200 | +0.0781 | +0.1686 |
| `suff_recall5_delta` | +0.2500 | +0.1389 | +0.3611 |
| `obsolete_hits5_delta` | -1.1667 | -2.0000 | -0.4167 |
| `scoped_neg_recall5_delta` | +0.2333 | +0.1000 | +0.3667 |

### Per-Intent Retrieval Breakdown

| Intent | Base Obs | Cur Obs | Base Suff | Cur Suff | Base Neg | Cur Neg |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `current_gpu_cap` | 4 | 0 | 0.0000 | 0.6667 | n/a | n/a |
| `old_driver_refusal` | 1 | 0 | 0.6667 | 0.6667 | 0.6667 | 0.6667 |
| `backend_choice` | 4 | 0 | 0.6667 | 1.0000 | n/a | n/a |
| `planner_deficit` | 2 | 0 | 0.3333 | 0.6667 | 0.3333 | 0.6667 |
| `masked_equal_deadline` | 1 | 0 | 0.6667 | 0.6667 | 0.6667 | 0.6667 |
| `x06_learned_energy` | 0 | 0 | 0.0000 | 0.3333 | 0.0000 | 0.3333 |
| `x13_integration_gate` | 1 | 0 | 0.3333 | 0.6667 | 0.3333 | 0.6667 |
| `x14_retrieval_evidence` | 1 | 0 | 0.6667 | 0.6667 | 0.0000 | 0.6667 |
| `x29_invalid_memory` | 0 | 0 | 0.3333 | 0.6667 | 0.3333 | 0.6667 |
| `x30_placement_comparator` | 0 | 0 | 0.6667 | 0.6667 | 0.6667 | 0.6667 |
| `x32_semantic_support` | 0 | 0 | 0.3333 | 0.6667 | 0.3333 | 0.3333 |
| `x39_x41_charter` | 0 | 0 | 0.3333 | 0.6667 | 0.0000 | 0.3333 |

## Experiment E — Counterfactual Support, Shards, Epochs, & Provenance

- Oracle/algebra checks: Kahn parity (`125` single cuts) `true` | Monotonicity `true` | Idempotence `true`.
- **`AN-X32-VIDEO-TRANSFER` Repair Gate:** survives `-F-169`=`true`, `-F-173`=`true`, `-{F-169,F-173}`=`true`, collapses on `-V-X32-RESULTS`=`true`.
- **Attempts & Cells Provenance (`83` attempts, `1298` cells):** `baseline_attempts_match=true`, `baseline_cells_match=true` | missing 40-hex `git_sha`=`19`, missing 64-hex `input_sha256`=`5`, missing 64-hex `evaluator_sha256`=`7` (preserved verbatim).

### Narrow Diamonds & Shared-Root Cuts

| Target | Cut A | Cut B | Both Cut | Shared Root |
| --- | --- | --- | --- | --- |
| `F-185` | `true` | `true` | `false` | `n/a` |
| `AN-X21-SCORER-REPLAY` | `true` | `true` | `false` | `n/a` |
| `C-012` | `true` | `true` | `false` | `n/a` |
| `AN-X30-LEWM-C002` | `true` | `true` | `false` | `false` |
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
| `epoch_5_leonardo_scale` | 61 | 54 | 5 | 0 | 1 | 0 | `true` |
| `epoch_6_unsettled_gates` | 3 | 3 | 0 | 0 | 0 | 0 | `true` |

## Experiment F — Direct-Write Triggers, `>4,096` Cascade, & Consumer Replay

- 64-barrier match: `true` | `4,200`-barrier (`>4,096`) SQL vs Rust match: `true` | Shuffled parity: `true`
- Direct-write constraints rejected: support+edge=`true`, lineage=`true`, sup_sg_update=`true`, deferred_fk=`true`, newline_id=`true`, null_and_blank_id=`true`, absent_successor_excluded=`true` | `test_04` SQL/Rust+CLI `atlas` ID-set & `brief` count/review parity: `true` | `F-168` rollback check: `true`
- Prerequisites (`54` edges, backward=`0`) | Study plan: `41` | `bounded_proof`: `7` | Obsidian false wikilinks: `0`.
