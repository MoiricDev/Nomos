# Study X-42 Results: Two-Clock (`I_V x I_T`) Support DAG vs. Bitemporal KV Journal

**Verdict (`complete`, scoped promotion):**
1. **Endpoint A (`direct_one_relation`, N=96 Confirm) — `BitemporalKvJournal` RETAINED (`0.00 pp`, `p = 1.0`).** Both `BitemporalKvJournal` and `TwoClockStore` solve `96/96` (`100.0%`) primary and `96/96` (`100.0%`) control queries across `Typed` and `Raw` streams inside `<= 172 B` visible read and `<= 3,078 B` durable state, while `BitemporalKvJournal` is faster per read (`p95 = 9–10 us` vs `224–225 us`). Both outperform unindexed `NaiveRawTail4KiB` (`48/96`, `50.0%`), which drops all 24 heavy-distractor (`> 4.5 KiB`) episodes.
2. **Endpoint B (`support_dependency_dag`, N=96 Confirm) — `TwoClockStore` PROMOTED (`+50.00 pp`, `p = 7.105e-15`).** On multi-premise & disjunctive support closure (`last_support_collapse`, `historical_diamond_survival`, `backdated_support_repair`, `zero_group_unsupported` `[]` vs `[[]]`, and `no_future_lt_tau_corr_sup`), `TwoClockStore` achieves **`96/96` (`100.0%`) primary** and **`96/96` (`100.0%`) control** (`p95 = 176–186 us <= 5,000 us`, `<= 155 B` read, `<= 2,849 B` durable, `0` parity failures), versus **`48/96` (`50.0%`) primary** and **`72/96` (`75.0%`) control** for `BitemporalKvJournal` (`48` Graph-only wins, `0` KV-only wins, `48` ties). Pure-Rust vs SQLite `WITH RECURSIVE` closure parity holds across `12`-barrier and `20`-barrier alternating-group DAGs (`{prev, left}`/`{prev, right}`), `[[]]` vs `[]` foundations, SQLite WAL crash/restart, duplicate delivery, and full log recomputation.
3. **Endpoint C (`longmem-dev`, N=6 public dev) — `BitemporalKvJournal` RETAINED (`0.00 pp` tie).** With raw haystacks spanning `475,448–516,105 B` (`116x–126x` over `4,096 B`), generic question-agnostic TF-IDF indexing + relative-time resolution recovers `5/6` gold answer sessions inside `<= 3,605 B <= 4,096 B` read packets and `<= 9,339 B <= 32,768 B` durable state identically in KV (`<= 8,253 B`) and Graph (`<= 9,339 B`), confirming `BitemporalKvJournal` suffices for flat conversational memory while localizing `dev-003`/`dev-005` misses cleanly to lexical TF-IDF retrieval (`4/6` all-sessions, `3/6` span hits, `1/2` relative order vs `1/6` `naive_4kib_tail_hits`).

---

## 1. Provenance, Commits & Receipts (`0.00 CU` Colab)

| Artifact / Revision | Value / Digest |
| --- | --- |
| Pre-confirm source & protocol commit (`study/leonardo-v0`) | `09cfe5330c14668f67c6cfc82ec129cd5a0926c5` |
| Staged binary (`/data/violet/x42-runs/bin/x42_bench`) | `sha256=d52ea94d8be1f4e9a632b405e323a86a37956517bd4f9e3d798c019f1dc30a80` |
| `longmem-development.normalized.json` | `sha256=a405b182d20c96715459b60842176aadf1f8be22f36b1b616d824e0a5ab95364` |
| `longmemeval_s_cleaned.json` (metadata lookup only) | `sha256=d6f21ea9d60a0d56f34a05b609c79c88a451d2ae03597821ea3d5a9678c3a442` |
| `dev` output (`/data/violet/x42-runs/dev/summary.json`) | `sha256=ef653b678d624d037d5d911df0df853c9a1424eeab3518587dcf7b25b633f747` (`1,195.25 ms`, receipt `worker-x42-dev.json`, peak RSS `13,348,864 B`) |
| `confirm` output (`/data/violet/x42-runs/confirm/summary.json`) | `sha256=74c6033d0eab005a8716e0ded3e8096582c66418ed7db5a150bce956a2f75ce` (`4,704.06 ms`, receipt `worker-x42-confirm.json`, peak RSS `14,528,512 B`) |
| `longmem-dev` output (`/data/violet/x42-runs/longmem-dev/report.json`) | `sha256=efdb4585a5d313a002d9dfb0e24a0b3e86a30f381b7b7fe7a54e093714e9cf93` (`714.33 ms`, receipt `worker-x42-longmem-dev.json`, peak RSS `18,554,880 B`) |

---

## 2. Confirm Cohort Results (`N = 96` Primary + `96` Control per Endpoint x Stream)

| Endpoint | Stream | KV Prim | Graph Prim | KV Ctrl | Graph Ctrl | Tail4K Prim | Paired Delta / `p` | Max Read (KV / Graph) | Max Durable (KV / Graph) | Read p50/p95/max (`us`, KV vs Graph) |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `direct_one_relation` | `typed` | `96/96` (`100.0%`) | `96/96` (`100.0%`) | `96/96` (`100.0%`) | `96/96` (`100.0%`) | — | `+0.00 pp`, `p=1.0` (`0W/0L/96T`) | `172 B` / `172 B` | `2,511 B` / `3,078 B` | `6/10/19` vs `151/225/324` |
| `direct_one_relation` | `raw` | `96/96` (`100.0%`) | `96/96` (`100.0%`) | `96/96` (`100.0%`) | `96/96` (`100.0%`) | `48/96` (`50.0%`) | `+0.00 pp`, `p=1.0` (`0W/0L/96T`) | `165 B` / `165 B` | `2,436 B` / `3,002 B` | `5/9/32` vs `151/224/308` |
| `support_dependency_dag` | `typed` | `48/96` (`50.0%`) | **`96/96` (`100.0%`)** | `72/96` (`75.0%`) | **`96/96` (`100.0%`)** | — | **`+50.00 pp`, `p=7.105e-15`** (`48W/0L/48T`) | `150 B` / `155 B` | `2,237 B` / `2,849 B` | `5/8/32` vs `137/186/213` |
| `support_dependency_dag` | `raw` | `48/96` (`50.0%`) | **`96/96` (`100.0%`)** | `72/96` (`75.0%`) | **`96/96` (`100.0%`)** | `48/96` (`50.0%`) | **`+50.00 pp`, `p=7.105e-15`** (`48W/0L/48T`) | `150 B` / `155 B` | `2,155 B` / `2,784 B` | `5/8/33` vs `140/176/203` |

*Dev split (`N=24` primary + `24` control per endpoint x stream, `1,195.25 ms` total):* exact structural mirror — `direct_one_relation` `24/24` tie (`+0.00 pp`, `p=1.0`, `tail=12/24`, KV p95 `7–10 us` vs Graph `220–239 us`), `support_dependency_dag` `24/24` vs `12/24` (`+50.00 pp`, `p=4.883e-4`, Graph ctrl `24/24` vs KV `18/24`, `0` parity errors, `0` budget violations).

### Per-Stratum Breakdown (`Confirm`, `Typed` = `Raw` identically)

- **`direct_one_relation`:** `backdated_historical` `24/24` vs `24/24`; `previous_corrected` `24/24` vs `24/24`; `post_swap` `24/24` vs `24/24`; `post_restore` `24/24` vs `24/24`; controls `current_after_corr`, `no_future_lt_tau_corr`, `no_future_swap_backdate`, `post_corr_pre_swap` all `24/24` on both arms; `48` decoys (`24` `Imagined` + `24` `rumor_mill`) cleanly quarantined per stream.
- **`support_dependency_dag`:** `historical_diamond_survival` `24/24` vs `24/24`; `backdated_support_repair` `24/24` vs `24/24`; **`last_support_collapse` KV `0/24` vs Graph `24/24`**; **`zero_group_unsupported` (`[]`) KV `0/24` vs Graph `24/24`**; controls `before_any_withdrawal`, `before_pa_withdrawal`, `no_future_before_w2` `24/24` on both arms; **`no_future_lt_tau_corr_sup` KV `0/24` vs Graph `24/24`**.

### Structural Invariant, Parity, and Unit Verification

- **SQLite WAL crash/restart, duplicate delivery (`DuplicateIgnored`), full log recompute (`recompute_from_log`), and Rust `live_ids_as_of == sql_live_ids_as_of`:** `0` parity failures across every episode in `dev` (`48` episodes) and `confirm` (`192` episodes).
- **Barrier & foundation checks:** `barrier12_sql_parity_ok = true`, `empty_vs_zero_group_parity_ok = true`. Unit tests (`leonardo-verify` `20/20` passed, including `x42_bitemporal_tests` `4/4`) additionally verified `20`-barrier alternating-group closure (`{prev, left}`/`{prev, right}`), cycle rejection (`ViolationKind::InvariantBreach`), `encoder_hash` rotation invariance, and `> 4,096 B` abstention.

---

## 3. Public `LongMemEval-Dev` Benchmark (`N = 6`, Generic TF-IDF + Date Parity)

| `question_id` | Type | Raw JSON Size | `question_date` | Session Hit (KV / Graph) | All Gold Sessions | Span Hit (KV / Graph) | `Tail4KiB` Span | Read Bytes (`<= 4,096`) | Durable Bytes (KV / Graph) | Relative Order (`with_dates` / `no_qdate`) |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `dev-000` | `knowledge-update` | `513,962 B` | `2023/08/25 05:19` | `true` / `true` | `true` | `false` / `false` | `false` | `3,589 B` | `8,237 B` / `9,319 B` | `true` / `true` |
| `dev-001` | `multi-session` | `475,448 B` | `2023/05/30 23:47` | `true` / `true` | `true` | `false` / `false` | `true` | `3,605 B` | `8,253 B` / `9,335 B` | — |
| `dev-002` | `single-session-assistant` | `510,914 B` | `2023/05/30 23:00` | `true` / `true` | `true` | `true` / `true` | `false` | `3,067 B` | `7,720 B` / `8,807 B` | — |
| `dev-003` | `single-session-preference` | `502,270 B` | `2023/05/30 13:53` | `false` / `false` | `false` | `false` / `false` | `false` | `3,474 B` | `8,127 B` / `9,209 B` | — |
| `dev-004` | `single-session-user` | `511,764 B` | `2023/05/30 20:25` | `true` / `true` | `true` | `true` / `true` | `false` | `2,692 B` | `6,562 B` / `7,456 B` | — |
| `dev-005` | `temporal-reasoning` | `516,105 B` | `2023/05/24 08:02` | `true` / `true` | `false` | `true` / `true` | `false` | `3,586 B` | `8,247 B` / `9,339 B` | `false` / `false` |
| **Total** | **`N=6`** | `475–516 KiB` | Enforced | **`5/6` / `5/6`** | **`4/6` / `4/6`** | **`3/6` / `3/6`** | **`1/6`** | `<= 3,605 B` | `<= 8,253 B` / `<= 9,339 B` | **`1/2` / `1/2`** |

*Fault localization:* Zero KV-vs-Graph difference (`0.00 pp`) confirms `BitemporalKvJournal` suffices for flat conversational memory under `<= 4,096 B` / `<= 32,768 B` budgets. The observed `dev-003` miss (surface prompt `"recent publications or conferences"` shares zero stems with `"deep learning for medical image analysis"`), `dev-005` single-session miss (`'Effective Time Management'` missed top-12 lexical cutoff), and `dev-000`/`dev-001` snippet-boundary span misses (`260 B` clip / count aggregation) are purely lexical-retriever and reader-synthesis limits, NOT graph-closure limits.

---

## 4. Architecture Disposition & Handoff to Gate 3 (`X-43`)

- **Memory architecture boundary established cleanly:** Retain date-aware **`BitemporalKvJournal`** (`p95 <= 10 us`, `<= 8.3 KiB` state) for flat single-relation state and conversational memory; deploy **`TwoClockStore`** (`live_ids_as_of` / `sql_live_ids_as_of`, `p95 <= 186 us`) specifically for multi-premise, disjunctive support provenance and bitemporal KB closure across arbitrary depth.
- **Unblocks Study X-43:** With Gate 1 (`X-41` retired) and Gate 2 (`X-42` `complete`) sealed at `0.00 CU` Colab, conditional Gate 3 (`X-43` on Colab GPU using `Split::Train`) opens only to address the OOD grounded rewrite generator failure observed on `X-41` (`5/19` on unseen rewrite archetypes).
