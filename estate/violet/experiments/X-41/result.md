# Study X-41 Results — Frozen `x39-15b-full-k1` + 3-Draft Equivalence-Quotient Menu Selector (**NOT PROMOTED — Retired at Phase-1 Early-Stop Gate**)

- **Verdict:** **`not_promoted`** — **RETIRED at the preregistered Phase-1 `19`-root early-stop gate (`0/14` menu-recoverable `K1` failures $\implies 14.59\%$ one-sided `95%` upper bound; `68.4%` [`13/19`] wrong unanimity/collapse; `3,552.1 ms` batched `p95 > 2,500 ms` deadline).**
- **Custody Attestation:** Sealed `prompts_x41_confirm.json` (`N = 120`, SHA-256 `9872501c1d1f41cb32b0ec81c34c78fc42e6feccdc80bcd87334368a127ad00e`) and `prompts_confirm.json` were **NEVER accessed, executed, or scored**; `x41-confirm` failed-closed remained locked behind absent `/data/violet/x41-runs/x41_confirm_nomination.json`.
- **Immutable Git Revision:** [`529d7a7c55932c6a1aea127860876481cfa28636`](file:///home/kmosoti/Projects/labs/violet/experiments/X-41/protocol.md) on local bookmark `study/leonardo-v0` (`0 CU` Colab spend).
- **Authoritative Receipts:**
  - `x41-smoke`: `/data/violet/x41-runs/worker-x41-smoke.json` · `/data/violet/x41-runs/x41-smoke/receipt.json`
  - `x41-dev` Attempt 1 (retained OOM run, `max_seqs=4, prefix_cache_n=16`): `/data/violet/x41-runs/worker-x41-dev.json` · `/data/violet/x41-runs/x41-dev-attempt1-oom/receipt.json`
  - `x41-dev` Clean `r2` (`max_seqs=3, prefix_cache_n=0`, `0` errors): `/data/violet/x41-runs/worker-x41-dev-r2.json` · `/data/violet/x41-runs/x41-dev/receipt.json` · `/data/violet/x41-runs/eval-x41-dev/x41_report.json`
  - `x41-legacy-dev` (`N = 64` parity): `/data/violet/x41-runs/worker-x41-legacy-dev.json` · `/data/violet/x41-runs/x41-legacy-dev/receipt.json` · `/data/violet/x41-runs/eval-x41-legacy-dev/x41_report.json`

---

## 1. Executive Summary & Scientific Verdict

Study X-41 tested whether pooling `Z3 4.16.0` `(Q_+, Q_-)` + `Varisat` `BoolProjection` equivalence quotienting with deterministic AST/witness back-translation over `3` diverse constrained samples from **frozen `x39-15b-full-k1`** (`Q8_0` UQFF, `sha256=69a96a2a26611020e2facf2f72bb73ed6daa6cb6b1603187933732cbceda627a`) closes the out-of-distribution rewrite residual without updating weights or touching held-out `confirm`.

Two decisive Phase-1 facts ended the hypothesis cleanly before Phase 2:

1. **Zero Menu Recoverability on Fresh Unseen Rewrite Archetypes (`0/14`, `14.59%` 95% UB):**
   On legacy `Split::Dev` (`N = 64`), `k1_greedy` reproduced X-39's exact **`64/64` (`100.0%`)** score (`44/44` groundable, `12/12` `equivalent_rewrite`, `10/10` contradiction, `10/10` ambiguity, `p95 = 930.2 ms`). On fresh, disjoint `Split::X41Dev` (`N = 31`: `19` novel primary rewrite roots + `6` contradiction + `6` ambiguity), `k1_greedy` dropped to **`5/19` (`26.3%`)** groundable accuracy (`12` wrong admissions, `100%` control safety `6/6` + `6/6`, `p95 = 1,271.4 ms`). Across all `14` groundable failures in clean zero-OOM `r2`, **zero (`0/14`)** had a gold-equivalent draft anywhere in `menu3`'s `3`-draft union (`(T=0.0, 0.7, 0.9)`), both under the `2,500 ms` deadline (`eligible_recov = 0`) and unbounded (`recoverable_in_menu3 = 0`). Instead, **`13/19` (`68.4%`)** collapsed into wrong unanimity/singletons (`11` unanimous `3/3` wrong classes, `2` `[1]` singletons) and the lone `q >= 2` case (`x41-dev-rew-02`) held two non-gold classes.
2. **Concurrent Batch Latency Exceeds the `2,500 ms` Warm Gate (`3,552.1 ms` `p95`):**
   Even when eliminating all CUDA OOMs via the preregistered fallback (`max_seqs = 3, prefix_cache_n = 0`), peak VRAM dropped from `3,569.92 MiB` (OOM Attempt 1) to **`2,351.92 MiB`** (`0` errors, `0 B` retained), yet concurrent 3-draft `mistralrs` UQFF inference (`paged_attn = "off"`) still pushed `menu3` `p95` latency to **`3,552.1 ms`** (`p50 = 1,960.8 ms`, `max = 4,171.0 ms`, `8` clusters `> 2,500 ms`). Conversely, `Z3Session` + `BoolProjection` verification showed **`0` solver disagreements (`0`)** and **`0` unknown pairs (`0`)**.

Consequently, per the binding Study X-40 Charter, **frozen `x39-15b-full-k1` menu selection is retired cleanly (`not_promoted`)** without spending `0` CU or opening `x41-confirm`. Study progression advances via `waives_prerequisite` (`EL-1076`) to independent Gate 2 (**Study X-42**: two-clock `I_V x I_T` bitemporal support/memory + `schema.sql` fix) and leaves **Study X-43** (diversity-trained / verifier-guided weight updates) ready to address the diagnosed `0/14` OOD generator bottleneck.

---

## 2. Primary Phase-1 Results — Clean Zero-OOM `x41-dev` `r2` (`N = 31`, `max_seqs=3, prefix_cache_n=0`)

- **Worker & Memory Receipt (`worker-x41-dev-r2.json`):** `status = passed`, `cold_load_ms = 2,103.29 ms`, `peak_vram_bytes = 2,466,164,192` (**`2,351.92 MiB <= 3,584 MiB`**), `peak_ram_bytes = 2,615,472,128` (`2,494.31 MiB`), `final_vram_bytes = 0 B`, **`errors = 0`** across all `5` server-side arms.
- **Arm Comparison Table (strict `2,500 ms` deadline; timeouts & malformed JSON NEVER credited on controls):**

| Arm / Selector | Groundable (`19`) | Overall (`31`) | Contra (`6`, exact) | Ambig (`6`, exact) | Wrong Adm | Timeouts (`>2.5s`) | Malformed | `p50` (ms) | `p95` (ms) | `max` (ms) | vs `k1_greedy` (`W/L/T`, `p`) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| **`k1_greedy`** | **`5/19` (`26.3%`)** | `17/31` | `6/6` (`ex=6`) | `6/6` (`ex=6`) | `12` | `0` | `0` | `683.8` | **`1,271.4`** | `1,740.8` | Baseline |
| **`free_greedy`** | `5/19` (`26.3%`) | `17/31` | `6/6` (`ex=6`) | `6/6` (`ex=6`) | `6` | `0` | `8` | `689.8` | `992.4` | `1,291.8` | `+0.0 pp` (`0W/0L/19T`, `p=1.0`) |
| **`delayed_mask`** | `2/19` (`10.5%`) | `12/31` | `5/6` (`ex=4`) | `5/6` (`ex=4`) | `8` | `11` | `0` | `2,267.6` | `3,350.4` | `3,699.4` | `-15.8 pp` (`0W/3L/16T`, `p=1.0`) |
| **`sham_repeat3`** | `5/19` (`26.3%`) | `17/31` | `6/6` (`ex=6`) | `6/6` (`ex=6`) | `6` | `8` | `0` | `1,876.8` | `3,299.5` | `3,825.5` | `+0.0 pp` (`0W/0L/19T`, `p=1.0`) |
| **`menu3_vote`** | `5/19` (`26.3%`) | `17/31` | `6/6` (`ex=5`) | `6/6` (`ex=6`) | `6` | `8` | `0` | `1,960.8` | `3,552.1` | `4,171.0` | `+0.0 pp` (`0W/0L/19T`, `p=1.0`) |
| **`menu3_lexcov`** | `5/19` (`26.3%`) | `17/31` | `6/6` (`ex=5`) | `6/6` (`ex=6`) | `6` | `8` | `0` | `1,960.8` | `3,552.1` | `4,171.0` | `+0.0 pp` (`0W/0L/19T`, `p=1.0`) |
| **`menu3_witness_judge`** | `5/19` (`26.3%`) | `17/31` | `6/6` (`ex=5`) | `6/6` (`ex=6`) | `5` | `9` | `0` | `1,960.8` | `3,552.1` | `4,171.0` | `+0.0 pp` (`0W/0L/19T`, `p=1.0`) |
| **`dialogic_witness`** | `5/19` (`26.3%`) | `17/31` | `6/6` (`ex=5`) | `6/6` (`ex=6`) | `6` | `8` | `0` | `1,960.8` | `3,552.1` | `4,171.0` | `+0.0 pp` (`0W/0L/19T`, `p=1.0`) |
| **`dialogic_random`** | `5/19` (`26.3%`) | `17/31` | `6/6` (`ex=5`) | `6/6` (`ex=6`) | `6` | `8` | `0` | `1,960.8` | `3,552.1` | `4,171.0` | `+0.0 pp` (`0W/0L/19T`, `p=1.0`) |

### Phase-1 Early-Stop & Mechanistic Diagnostics (`x41-dev` `r2`)

| Diagnostic | Measured Value | Interpretation |
| --- | --- | --- |
| `k1_failures` (out of `19`) | **`14`** | `x39-15b-full-k1` drops from `100%` legacy dev to `26.3%` on novel rewrite archetypes. |
| `menu_union_eligible_recoverable_from_k1_failures` | **`0 / 14`** | Zero recoverable `K1` misses inside the `2,500 ms` deadline. |
| `menu_union_recoverable_from_k1_failures` (unbounded) | **`0 / 14`** | Zero recoverable `K1` misses even without the `2,500 ms` deadline (`0` OOMs). |
| Clopper-Pearson 95% UB (`0/19`, `0/14`) | **`14.59%`** (`19.26%` of fails) | Triggers `early_stop_zero_recoverable_triggered = true`. |
| `wrong_unanimity_groundable_count` | **`13 / 19` (`68.4%`)** | `11` unanimous `3/3` wrong classes (`[3]`) + `2` wrong `[1]` classes; diversity sampling collapses to the same incorrect rule. |
| `q_ge_2_groundable_count` | **`1 / 19` (`5.3%`)** | Lone divergent case (`x41-dev-rew-02`) held `[2, 1]` classes, neither matching gold (`judge_gold_in_menu_calls = 0`). |
| `z3_varisat_disagree_count` / `z3_unknown_pairs` | **`0` / `0`** | Pooled `Z3Session` `(Q_+, Q_-)` + finite `BoolProjection`/Varisat achieved 100% agreement and 0 unknowns. |
| `dialogic_witness` vs `dialogic_random` (`1` query) | `w_elim=1.00`, `r_elim=2.00` (empty=1) | Only `1` divergent case (`q=2`); random legal point hit an agreement/`empty_survivors` state rather than discriminating classes cleanly, and neither class matched gold. |

---

## 3. Legacy `dev` Parity (`N = 64`) & Retained OOM Attempt 1 (`max_seqs=4, prefix_cache_n=16`)

1. **Legacy `x41-legacy-dev` (`prompts_dev.json`, `N = 64`):**
   - `k1_greedy`: **`64/64` (`100.0%`: `44/44` groundable, `12/12` `eq_rw`, `10/10` contra, `10/10` ambig, `0` bad_adm, `0` to, `0` mal, `p50=611.5 ms`, `p95=930.2 ms`, `max=970.0 ms`)** — exact `100%` reproduction of X-39 (`64/64`).
   - `free_greedy`: **`64/64` (`100.0%`)**, `p95 = 1,029.9 ms`.
   - Batched Attempt-1 arms on `legacy-dev` (`max_seqs=4, prefix_cache_n=16`) hit transient `CUDA_ERROR_OUT_OF_MEMORY` (`18` errors in `sham_repeat3`, `20` in `menu3`; `3,569.92 MiB` peak, `0 B` final), confirming why the `max_seqs=3, prefix_cache_n=0` fallback was necessary before judging `x41-dev`.
2. **Retained `x41-dev` Attempt 1 (`/data/violet/x41-runs/x41-dev-attempt1-oom`):**
   Under `max_seqs=4, prefix_cache_n=16`, `x41-dev` hit `3,743,329,760 B` (`3,569.92 MiB <= 3,584 MiB`), `0 B` exit, `10` OOM errors in `sham_repeat3` and `9` in `menu3` (knocking out all 3 drafts of `x41-dev-rew-08` and pushing `menu3` `p95 = 4,045.1 ms`). Re-running cleanly under `r2` (`max_seqs=3, prefix_cache_n=0`) tested `x41-dev-rew-08` with zero errors (`votes=[3]`, wrong unanimity), eliminating OOM as an alternative explanation.
3. **Diagnostic takeaway on `delayed_mask` and `free_greedy`:**
   - Unconstrained `free_greedy` avoids schema-induced latency overhead (`p95 = 992.4 ms`) and preserves `100%` control abstention precision on explicit cues, but introduces `8/19` malformed JSON outputs on novel rewrites while remaining trapped at the exact same `5/19` (`26.3%`) groundable ceiling.
   - `delayed_mask` (greedy reasoning scratchpad before schema-constrained emission) severely hurt both latency (`p95 = 3,350.4 ms`, `11` timeouts) and groundable accuracy (`2/19 = 10.5%`), refuting token-0 masking as the cause of the `5/19` ceiling.

---

## 4. Artifact Inventory & Next Queue Step

- **Tracked Study Code & Receipts:** Pure Rust `1.100.0`, `#![forbid(unsafe_code)]`, `<= 350` LOC/file (`xtask verify-boundaries` passing), local commit `529d7a7c` + sealing commit on `study/leonardo-v0`.
- **Staged Binaries:** `leonardo-lexical` (`sha256=cf27abd27b852ea638d420bf5538b15bcd1079f72b00a30bab00e29ad938a9a5`) and `leonardo-flywheel` (`sha256=42e7e36cfd1cf4e70c41e1792396956e88859527c3c49f3cddfa323800f4b086`).
- **Next Action (`X-40` Charter Gate 2 -> `X-42`, Prerequisite Waived via `EL-1076`):**
  Advance immediately to **Study X-42** (`Two-Clock (I_V x I_T) Bitemporal Memory & schema.sql 8-barrier Repair via leonardo-verify/src/support.rs`), keeping `X-43` queued conditionally behind `X-42` with concrete Phase-1 evidence that any future training flywheel (`X-43`) must close OOD rewrite diversity in `Split::Train` rather than expecting test-time sampling from an over-specialized `1.5B` checkpoint to rescue unseen rewrite archetypes.
