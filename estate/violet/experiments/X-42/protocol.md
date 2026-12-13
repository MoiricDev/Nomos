# Study X-42 Preregistered Protocol (`I_V x I_T` Bitemporal Memory & Provenance vs. Bitemporal KV Journal)

## 1. Objective & Governance Binding

Per [Study X-40 Decision Charter (Gate 2)](file:///home/kmosoti/Projects/labs/violet/experiments/X-40/decision-charter.md), [GPT-6.2 Astra Orthogonal PI Ruling](file:///home/kmosoti/Projects/labs/violet/experiments/X-40/orthogonal-substrate-pi.md), and `EL-1076` (unblocking Gate 2 following `X-41` Phase-1 early-stop retirement), Study X-42 measures whether a pure-Rust two-clock (`valid_time x transaction_time`) positive-support hypergraph engine (`TwoClockStore`, `crates/leonardo-verify/src/bitemporal/`) outperforms a maximally competent date-aware append-only bitemporal KV journal (`BitemporalKvJournal`) under identical admission policies, `question_date` clamping, `<= 4,096 B` visible read caps, `<= 32,768 B` durable state caps, and registered read-time latency bounds on `fedora-blade` (`0 CU` Colab).

## 2. Registered Inputs, Binaries & Scope Lock

- **Colab spend:** `0.00 CU` (CPU-only `fedora-blade` worker via `./workflow/run-queued`).
- **Implementation:** Pure Rust `1.100.0`, edition `2024`, `#![forbid(unsafe_code)]`, `<= 350` LOC/file across `crates/leonardo-verify/src/bitemporal/` and `x42_bench`.
- **Staged release binary:** `/data/violet/x42-runs/bin/x42_bench`
  - `sha256`: `d52ea94d8be1f4e9a632b405e323a86a37956517bd4f9e3d798c019f1dc30a80`
- **Public LongMemEval dev artifacts (zero access to `custody/` or `longmem-sealed-60`):**
  - `/data/violet/x29-runs/h3/longmem-development.normalized.json` (`sha256`: `a405b182d20c96715459b60842176aadf1f8be22f36b1b616d824e0a5ab95364`, `N = 6`)
  - `/data/violet/x29-runs/h3/source/longmemeval_s_cleaned.json` (`sha256`: `d6f21ea9d60a0d56f34a05b609c79c88a451d2ae03597821ea3d5a9678c3a442`, metadata lookup strictly by public dev `question` string)

## 3. Experimental Arms & Matched Resource Budgets

Both engines run under identical admission rules (`Observed`/`Admitted` admitted; `Imagined` quarantined; non-authoritative `authority_key` quarantined; `IrrelevantNote` ignored from structured memory index; `duplicate event_id` idempotent), identical `question_date` upper bounds on `(as_of_v, as_of_t)`, identical `<= 4,096 B` serialized visible read packet limits (`MAX_VISIBLE_READ_BYTES = 4_096`), and identical `<= 32,768 B` maintained durable state budgets (`MAX_DURABLE_STATE_BYTES = 32_768`):

1. **`BitemporalKvJournal` (Baseline):** Date-aware append-only `(I_V x I_T)` KV journal versioning facts (`AssertFact`, `CorrectFact`), target presence declarations, and direct withdrawals (`WithdrawNode`), without recursive hypergraph support-group closure.
2. **`TwoClockStore` (Treatment):** SQLite WAL + pure-Rust fixed-point and arbitrary-depth SQL `WITH RECURSIVE` closure (`Live_{(v,t)}(u)`) versioning assertions AND support groups/members on `(valid_time, tx_time)`, enforcing acyclic support DAGs and explicit `[[]]` empty foundation vs `[]` zero-group unsupported distinction.
3. **`NaiveRawTail4KiB` (Diagnostic Reference on Raw Stream):** Unindexed sliding tail of the last `<= 4,096 B` of raw surface logs without structured bitemporal storage.

Each benchmark split runs independently on BOTH **Typed** (`typed_events`) and stateful **Raw** (`raw_lines` via `parse_raw_log`) streams across identical episodes:

- **Endpoint A — `direct_one_relation` (`Dev`: 12 episodes, 24 primary + 24 controls; `Confirm`: 48 episodes, 96 primary + 96 controls):** Bounded warehouse/door/holder relations with valid-time updates, entity swaps (`SWAP`), prior-state restores (`RESTORE`), heavy `> 4.5 KiB` irrelevant distractor chatter, `Imagined` and untrusted decoys, `encoder_hash` rotation (`enc-v1 -> enc-v2`), `1` backdated correction (`tau_corr`), `PreviousValue` history, and no-future (`as_of_t < tau_corr`) controls.
- **Endpoint B — `support_dependency_dag` (`Dev`: 12 episodes, 24 primary + 24 controls; `Confirm`: 48 episodes, 96 primary + 96 controls):** Bounded derived decisions (`allow`/`deny`) backed by disjunctive hypergraph groups (`{p1, p2} | {q1}`), `1`-of-`2` diamond survival, last-support collapse, backdated support-link correction (`CorrectSupportGroup`), explicit `[[]]` vs unsupported `[]`, and no-future controls (`as_of_t < tau_corr`).
- **Endpoint C — `longmem_dev` (`N = 6` public dev):** 100% question-agnostic TF-IDF turn indexer + generic English relative-time parser (`"yesterday"`, `"N days/weeks/months ago"`, `"last <Weekday>"`) feeding identical dated turns into `BitemporalKvJournal` and `TwoClockStore` under `question_date`, `<= 4,096 B` read packets, and `<= 32,768 B` durable indices, compared against `missing_question_date` (`use_dates = false`) and unindexed `4 KiB` raw tail baselines.

## 4. Preregistered Parity, Latency, and Promotion Gates

Promotion of **`TwoClockStore`** on any claimed endpoint requires **ALL** of the following simultaneously:
1. **`100%` finite control accuracy** across all historical, current, `as_of_t < tau_corr`, swap, restore, irrelevant-edit, `Imagined`, and authority-gate controls (`Typed` and `Raw`).
2. **`0` parity failures** across incremental vs SQLite WAL crash/restart vs duplicate delivery vs full log recomputation vs SQL `sql_live_ids_as_of` across `>= 12` alternating-group barriers (`{prev, left}`/`{prev, right}`) and `[[]]` vs `[]` foundations.
3. **`0` byte-budget violations** (`visible_read_bytes <= 4,096`, `durable_state_bytes <= 32,768`).
4. **Registered read-time latency:** per-query read `p95 <= 5,000 us` (`5 ms`) for both `BitemporalKvJournal` and `TwoClockStore`.
5. **Paired effectiveness gate:** `>= +5.0 pp` gain over `BitemporalKvJournal` with exact two-sided binomial sign test `p < 0.05`.
   - **Architectural decision rule:** Any endpoint on which `BitemporalKvJournal` ties or matches `TwoClockStore` (`delta < +5 pp` or `p >= 0.05`) **retains `BitemporalKvJournal`** for that workload class; `TwoClockStore` is retained/promoted **only** for endpoints clearing all 5 gates (notably multi-premise/disjunctive support provenance and SQLite KB temporal closure). Raw-extractor failures vs typed-input failures are attributed separately.
