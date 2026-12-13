# Study X-40 Knowledge DB Epistemic Curation & Ablation Audit (`xtask kb-audit`)

- **Review Date:** `2026-11-25` | **KB Inputs SHA-256:** `7636d2e6d35a9279acf6ae015e1821ae1b49a4b92d76f73446f94d1f5520b5f6`
- **All Gates Passed:** `true` (`sql_rust_parity=true`, `zero_orphan_sources=true`, `zero_unbacked_analyses=true`, `zero_unbacked_decisions=true`, `x32_repaired=true`)

## Experiment A — Structural Ablation Ladder

| Stage | Total | Live | Collapsed | Collapsed Ordinary Edges |
| --- | ---: | ---: | ---: | ---: |
| `1_baseline_stored_compat` | 914 | 895 | 19 | 0 |
| `2_queue_order_only` | 914 | 895 | 19 | 0 |
| `3_endpoint_closure_only` | 914 | 893 | 21 | 2 |
| `4_section1_52_plus_endpoints` | 914 | 763 | 151 | 80 |
| `5_curated_final_state` | 1017 | 866 | 151 | 80 |

### Epistemic Strata (`epistemic_strata`)

| Stratum | Total | Live |
| --- | ---: | ---: |
| `active_reference` | 312 | 312 |
| `active_relation_or_lineage` | 246 | 246 |
| `measured_finding` | 183 | 183 |
| `historical_withdrawn` | 151 | 0 |
| `design_vocabulary` | 34 | 34 |
| `negative_constraint` | 23 | 23 |
| `scoped_empirical` | 18 | 18 |
| `bounded_proof` | 14 | 14 |
| `current_policy` | 12 | 12 |
| `risk_register` | 12 | 12 |
| `open_hypothesis` | 6 | 6 |
| `promoted_capability` | 6 | 6 |

## Experiment B & D — Exact-ID & Search Stress Audits

- Original IDs (`914`): historical rank-1 `914/914`, live rank-1 `763/763`, withdrawn active leaks `0`.
- Search stress (`>200` withdrawn matches): `live_found=true`, `suppressed_count=250`, `AN-X28 n/a=true`, `"4096 MiB" obsolete_live=0`, `"No implementation" obsolete_live=0`.

## Experiment C — 36-Query Natural-Language Retrieval Ablation (`12 Intents x 3`)

| Arm | Mean nDCG@5 | Mean MRR | Mean Suff Recall@5 | Obsolete Authority Hits@5 | Mean Scoped Neg Recall@5 |
| --- | ---: | ---: | ---: | ---: | ---: |
| `baseline_active` | 0.1772 | 0.3333 | 0.3889 | 7 | 0.3333 |
| `curated_active` | 0.1946 | 0.3426 | 0.5000 | 0 | 0.4167 |

## Experiment E — Counterfactual Support, X-32 Acceptance Gate, & Provenance Completeness

- **`AN-X32-VIDEO-TRANSFER` Repair Gate:** survives `-F-169`=`true`, `-F-173`=`true`, `-{F-169,F-173}`=`true`, collapses on `-V-X32-RESULTS`=`true`.
- **Attempts Provenance (`83` total):** missing 40-hex `git_sha`=`19`, missing 64-hex `input_sha256`=`5`, missing 64-hex `evaluator_sha256`=`7` (preserved verbatim without fabrication).

### Top Single-Premise Counterfactual SPOFs

| Premise | Kind | Non-Edge Losses | Edge Losses | Lost Decisions | Hedged Survivors |
| --- | --- | ---: | ---: | --- | --- |
| `V-X39-RESULT` | `node` | 8 | 0 | `V-D-X40-ASTRA-CHARTER` | `` |
| `V-X39-RESULT-PINS` | `node` | 8 | 0 | `V-D-X40-ASTRA-CHARTER` | `` |
| `V-X40-ASTRA-REVIEW` | `node` | 6 | 0 | `V-D-X40-ASTRA-CHARTER` | `` |
| `V-X13-CLEANUP-COMPILED` | `node` | 4 | 1 | `V-D-CLEANUP-COMPILE` | `` |
| `V-X13-CLEANUP-COMPILED-RECEIPTS` | `node` | 4 | 1 | `V-D-CLEANUP-COMPILE` | `` |
| `V-X37-RESULT` | `node` | 4 | 0 | `` | `` |
| `V-X37-RESULT-PINS` | `node` | 4 | 0 | `` | `` |
| `V-X38-RESULT` | `node` | 4 | 0 | `` | `` |
| `V-X38-RESULT-PINS` | `node` | 4 | 0 | `` | `` |
| `V-X40-MATH` | `node` | 4 | 0 | `V-D-X40-ASTRA-CHARTER` | `` |
| `V-HOST` | `node` | 3 | 2 | `` | `` |
| `V-X32-EVIDENCE-SELECTION-PINS` | `node` | 3 | 2 | `V-D-X32-KEEP-ELIGIBLE-CONTEXT` | `` |

## Experiment F — Contract & Consumer Replay

- 64-barrier SQL vs Rust parity: `true` | Shuffled insertion parity: `true` | Prerequisites (`54` edges, backward=`0`) | Study plan rows: `41` | Obsidian false code/math wikilinks: `0`.
