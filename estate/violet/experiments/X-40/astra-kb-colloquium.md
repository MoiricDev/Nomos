# Study X-40 Scholarly KB Peer Colloquium (`GPT-6.2 Astra xhigh`)

- **Reviewer Model:** `gpt-6.2-astra` (`model_reasoning_effort="xhigh"`, `sandbox=read-only`)
- **Codex Session:** `01a213c0-b73d-7b33-bae8-00e38729520f`
- **Target Repository State:** Commit `442bd0258dda0c5ffdb96ea263705ec8b80e5ce5` (`knowledge/violet.sqlite3` SHA-256 `ca771511290500233d943727f5a36b50251c549417615ac00403b34824733d76`)
- **Custody Attestation:** Zero `prompts_confirm.json` or per-item `confirm` prose accessed.

---

## Round 1 — Full-Pass Epistemic, Structural, & Ablation Specification

**Adopt the curation before X-41 as a versioned overlay.** Withdraw obsolete assertions and policies. Keep dated observations available as evidence, including failed qualifications and unsuccessful candidates. Make the unit of support a proposition with a specified cohort, comparator, endpoint, and scope. Several of the most consequential errors in this database come from attaching a valid receipt to a different proposition.

I audited the clean checkout at Git commit `442bd0258dda0c5ffdb96ea263705ec8b80e5ce5`. The SQLite SHA-256 was `ca771511290500233d943727f5a36b50251c549417615ac00403b34824733d76`. The imported graph in this revision is `source/Post-AR Knowledge Graph.json`, SHA-256 `a936bab7856f6f4ecafb0b957b9c4c7f60a56390759425fa9b9d2ac208e4ea2a`. I inspected the database read-only, the six manifested shards, the builder, the readers, and the X-33 contracts. I also ran read-only counterfactual queries and an isolated synthetic closure fixture. No holdout prompts or per-item confirm prose were accessed. The checkout remains unchanged. [Shard manifest](/home/kmosoti/Projects/labs/violet/knowledge/records/manifest.json) · [Database schema](/home/kmosoti/Projects/labs/violet/knowledge/schema.sql)

| Baseline observation | Verified result |
|---|---|
| Record population | 422 nodes, 209 ordinary edges, 182 findings, 66 analyses, 35 lineage events. Total 914. |
| Liveness | 895 live, 19 directly revoked, 19 collapsed. The stored corpus currently exhibits **zero additional support-induced collapses**. |
| Support coverage | 69 groups for 68 records. **32 groups are empty foundations**. Only 36 distinct records have a nonempty support group. Of 57 live analyses, 34 have groups and 23 lack them. All six current decisions and both supported imported claims lack groups. |
| Queue order | X-32 is first, X-31 second, X-23 fourth, X-30 eleventh, X-00 twenty-first, and X-11 twenty-fourth. Exactly **two** of 54 prerequisite edges point backward in the current order. |
| Review and edges | SQL flags 16 records for review. The Rust Atlas support-only calculation flags zero on this snapshot. All 209 ordinary edges are live, but **two**, both incident on X-36, currently have a collapsed endpoint. |
| Sources | 256 sources with **68** distinct raw `kind` strings, including 65 among the 231 locally added sources. Ten are isolated on the citation/record graph under review. Nine of those ten already occur by path in `study_evidence`. |

## 1. Binding disposition register

`LIVE` means a record can answer a question within its declared role. Give active retrieval at least these roles: measured finding, bounded proof, negative constraint, current policy, open hypothesis, design vocabulary, risk, and historical observation. A search for the current GPU budget and a search for why qualification once failed should return different evidence. A dated observation can legitimately serve the second query years after its operational advice expired.

The following is the complete disposition for the requested ID families. Ranges are inclusive.

| Records | Binding disposition |
|---|---|
| `C-001`, `C-002`, `C-006`, `C-013`, `C-014` | Withdraw the contradicted proposition. Preserve its assessment, counterexample, sources, and tested scope. For `C-002`, retain `F-05` as direct evidence against the one-step guarantee. EL-018 currently leaves the proposition live. |
| `C-003`, `C-005`, `C-007`, `C-008`, `C-011`, `C-015`, `C-016` | Withdraw from the active claim register as unsupported generalization, transfer, architecture, or guarantee. Record the imported verdict exactly. Lack of support does not establish the universal negation. |
| `C-009`, `C-010` | Withdraw as conflicts with owner direction and repository identity respectively. These are authority/scope dispositions. |
| `C-004`, `C-012` | Keep live. `C-004` is a demonstrated mechanism in CDC. `C-012` is vendor-documented conditional capability. Its imported instruction to block GPU work pending qualification needs an as-of scope and the current-boot X-00 rule. |
| `D-001`–`D-010` | Retire all ten as undated Phase-0 decision authorities. Preserve their distinct subjects: workspace scope, Tesseract identity, candidate choice, GPU policy, backend gate, benchmark progression, assurance semantics, telemetry semantics, update policy, and interfaces. Carry still-operative clauses forward through their controlling specification or dated decision. In particular, retiring `D-002`, `D-007`, and `D-008` must preserve the scoped identity and assurance semantics they described. |
| `R-NO-CODE`, `R-MONOREPO`, `R-GPU-PRIMARY`, `R-4GIB`, `LAB` | Retire the Phase-0 planning directives and the original planning-only lab description. `R-MONOREPO` was a workspace-creation instruction. Its accomplishment is historical provenance. |
| `R-CPU-REF`, `R-HUMAN-GATE`, `R-INTEGRATION-OPTIONAL`, `R-NO-HOST-CHANGES`, `R-REPRO`, `R-RUST` | Keep as scoped requirements. The CPU reference governs differential checks. The host-mutation boundary governs experimental actions. The deployment gate governs release. Bind `R-RUST` to the current project rule and toolchain. Remove expired planning qualifiers from active display through the overlay. |
| `HW-CPU`, `HW-GPU` | Keep as host identity records, grounded in `F-16`/`V-HOST`. Project the measured six cores/twelve threads and RTX 3060 Laptop with 6,144 MiB physical VRAM. Suppress the embedded 4 GiB operating claim in `HW-GPU`. |
| `HW-RAM`, `HW-BUDGET`, `HW-ENFORCE`, `HW-GRAD`, `HW-BACKEND`, `HW-DEVICE-Q` | Retire these imported assumptions and pending qualification instructions. Preserve the distinctions among physical memory, kernel-visible memory, worker allowance, and allocation enforcement. `F-16` observed 31.2 GiB visible RAM. The current worker allowance is 16,000,000,000 bytes. GPU policy specifies 4,000,000,000 bytes total and a 3,584 MiB operating limiter. Historical qualification is not authorization for the present boot. [Workstation policy](/home/kmosoti/Projects/labs/violet/research/workstation.md:8) |
| `W-00`–`W-10` | Retire all eleven as executable work packages. Preserve the deliverables, study crosswalk, and original dependencies for audit. |
| `H-001`, `H-002`, `H-003`, `H-010` | Withdraw as active commitments of the original program. X-03 and X-04 failed their scoped comparisons. X-07 lacked qualified constituents and its handoff diagnostic missed the standalone control. X-00 established a different operating envelope. Record `H-003` as gated/unqualified and `H-010` as superseded in policy. A 3,584 MiB pass does not decide the original 4,096 MiB MPS hypothesis. |
| `H-004`–`H-009` | Keep as hypotheses, each with its surviving question. `H-004` needs an endpoint and deadline across X-06/X-16/X-34/X-38. `H-005` carries X-08’s retention failure. `H-006` carries the matched indexed-control tie in X-10. `H-007` carries scoped-script parity in X-12. `H-008` is bounded by simulated X-11 evidence. `H-009` remains an open comparative efficiency claim. None receives positive-evidence status merely by surviving. |
| `A-AR`, `A-CLASSICAL`, `A-JEPA`, `A-MASK`, `A-DFM`, `A-EBM`, `A-SSM`, `A-GRAPH`, `A-HYBRID`, `A-REPLAY` | Keep all ten as architecture vocabulary. Associate tested instances and their dispositions. An X-03 loss is evidence about that planner and comparator. It cannot revoke the JEPA family node. |
| `M-ENC`, `M-PRED`, `M-SIG`, `M-MASK`, `M-EVIDENCE`, `M-EXACT`, `M-COUNTER`, `M-STREAM`, `M-RECON`, `M-AUTH`, `M-SYNTH`, `M-DEC` | Keep all twelve as mechanism definitions. Require implementation-specific evidence for any claim of operation, assurance, or superiority. |
| `K-001`–`K-012` | Keep all twelve as risk descriptions. Distinguish observed instances, mitigations, and residual risk. A successful qualification does not eliminate the allocation-overrun risk on another boot or stack. |
| `I-TASK`, `I-CAND`, `I-ASSR`, `I-EVID`, `I-RECON`, `I-EXPR`, `I-LEARN` | Keep all seven as draft interface descriptions. Search for implemented contracts must require a versioned implementation witness. |
| `F-01`–`F-19`, `F-21`–`F-182` | Keep as scoped findings, subject to the field-level corrections below. This explicitly keeps `F-168` and `F-173` live and unrevoked. |
| `F-20`, `V-POLICY` | Withdraw the old envelope as current authority. `V-POLICY` describes 4 GB host RAM and 2 GB VRAM while its URL points to the mutable `workflow/policy.json`, now v3. Preserve the old text with its historical revision. Create a separately pinned v3 policy authority. |

**Five of the six proposed finding withdrawals would discard valid observations.** `F-17` and `F-21` measured particular workers. `F-18` and `F-22` observed unsupported limit readback on particular leaves. `F-26` recorded a pre-CUDA refusal caused by a driver mismatch and performed no allocation trial. Keep all five with date, worker, stack, policy revision, and test stage. Expire their present-tense implications. `F-20` is the exceptional row because it asserts the effective policy itself.

The following corrections govern the finding ranges above and the associated analyses.

- **Qualification and retrieval.** Keep `F-25`, `F-27`, `F-30`, `F-58`, and `F-152` with their original denominators and as-of dates. Link later qualification, film evidence, and `F-153` where earlier prose says “pending,” “unavailable,” or “unmeasured.” X-14’s 8/10 versus 4/10 structured-query pilot, 24/24 synthetic tie, and failed later development gate answer three different questions. None establishes the proposed held-family harness gain.
- **X-06, X-13 and X-16.** Keep `F-67`, `F-84`, and `F-86` as distinct exact-enumeration, fitted-control, and learned-energy results. `pilot_verified` on X-06 does not qualify the learned ranker. Keep `F-68`, `F-91`, `F-101`, `F-104`, and `F-105`. The adaptive phase loss, witness headroom, and same-information parity argument remain usable while X-13’s integration gate waits. X-16’s prototype cohort is already superseded. `F-32` is a literature finding and cannot establish the v1.1 local score.
- **X-29.** Keep `F-56` as a compound descriptive report, with separate scope for its grammar, causal, ScienceWorld, and LongMemEval clauses. The omitted query date and exceeded read budget invalidate the intended memory comparison. Preserve that methodological discovery as a live negative finding. Its present analysis ID, `AN-X29-LONGMEMEVAL-CONFOUND`, is itself revoked while it is the source of EL-016 and EL-017. Give the diagnosis a scoped successor. An invalid measurement and a valid diagnosis of its invalidity need separate identities.
- **X-30.** Keep `F-53`, `F-55`, `F-59`, and `F-155`–`F-166`. Distinguish forecast correspondence, actual-endpoint diagnostics, deployable placement, pair ordering, secondary calibration, and prospective replication. `F-162` remains a positive secondary measurement. `F-164` owns the subsequent failed advancement gate. In `AN-X30-LEWM-C002`, `+0.00812` is forecast correction versus **fixed** pixel geometry. The contrast versus calibrated geometry is about `−0.0018`. The `0.256` score cited in the estimand is the privileged actual-endpoint arm. Correct “C-002 confirmed” to identify the proxy/placement dissociation. [X-30 paired contrasts](/home/kmosoti/Projects/labs/violet/experiments/X-30/pusht/pair-readout-result.md:16) · [Actual-endpoint diagnostic](/home/kmosoti/Projects/labs/violet/experiments/X-30/pusht/action-diagnostic-result.md:37)
- **X-32 and X-40.** Keep `F-167`–`F-179` with distinct roles for typed match, timing, quotation identity, semantic support, extraction, and evidence selection. `F-168` and `F-173` concern different outcomes. Keep `F-180` and `F-181` as bounded counterexamples and arithmetic. Keep `F-182` as a synthesis with separately grounded empirical clauses. Its X-30 `−0.06357` is the native-view contrast, and X-08’s 98.40-point forgetting belongs to current-examples-only training. Uniform replay lost 16.40 points. The proposed TEM/CLS allocation is a research decision. [PushT view comparisons](/home/kmosoti/Projects/labs/violet/experiments/X-30/pusht/results.md:11) · [X-08 replay results](/home/kmosoti/Projects/labs/violet/experiments/X-08/continual-replay/result.md:15)
- **Measurement labels.** `AN-X01-BACKEND` abbreviates a warmed **16-update trial** as a training step. `AN-X04-MASKED` pairs the equal-deadline point estimate with the interval reported for ordinary behavioral success. `AN-X17-JEPA-NEARMISS` has only a lower CI endpoint. Correct each through a sourced overlay and represent unavailable bounds as null. Treat X-39’s observed rates and paired comparisons as empirical results. Reserve `proved` for the precise property discharged by a proof or exhaustive check. [X-01 timing unit](/home/kmosoti/Projects/labs/violet/experiments/X-01/README.md:89) · [X-04 distinct endpoints](/home/kmosoti/Projects/labs/violet/experiments/model-comparisons/README.md:83)

Retain `AN-X03-PLANNER`, `AN-X17-JEPA-NEARMISS`, and the corrected X-30 result as live negative constraints. The same rule applies to historical comparisons embedded in already-revoked rows such as `AN-X35-ZERO-SHOT-FRONTEND` and `AN-X37-FLYWHEEL-VS-B0-WITNESS`. Preserve the recorded supersession of the candidate choice and publish scoped observation successors for the earlier comparisons. X-39 changed which candidate to use. It did not change what the earlier candidates scored.

## 2. Canonical study sequence

These are **ledger positions**, read left to right. I verified all 41 distinct study IDs and all 54 stored prerequisite edges against this order. There are zero violations.

| Positions | Studies in exact order | Intellectual progression |
|---|---|---|
| 1–5 | `X-00 X-01 X-02 X-21 X-22` | Hardware, backend, exact worlds, offline scorer, external scorer transfer |
| 6–17 | `X-03 X-04 X-05 X-06 X-07 X-08 X-15 X-16 X-17 X-18 X-19 X-20` | Planning, editing, energy, hybrid and replay tests, followed by matched architecture falsifications |
| 18–22 | `X-23 X-24 X-25 X-26 X-27` | Proposal composition, direct weight interventions, native modules, capability atlas |
| 23–31 | `X-09 X-10 X-11 X-12 X-28 X-29 X-30 X-31 X-32` | Assurance, causal evidence, reconciliation, admission, composite and media audits |
| 32–39 | `X-33 X-34 X-35 X-36 X-38 X-37 X-39 X-40` | Formal kernel, solver headroom and admission, closed neural gate, subsecond solver policy, flywheel scaling, synthesis |
| 40–41 | `X-14 X-13` | Unsettled held-family retrieval and pairwise integration gates |

This is a canonical reading and dependency order. Preserve actual event chronology in dated receipts and `epistemic_lineage.seq_order`. The placement of X-38 beside X-36 and the two open gates at the end are editorial choices. X-30 must precede X-31 and X-32 even though X-30 retains open branches.

`knowledge/build.py` derives `position` from ledger array order. I found no in-repository executable consumer that binds a particular old integer to a particular study. There **is** a behavioral dependency on order: workflow documentation tells the lead to use the ordered ledger to choose work, `brief` and both Atlas implementations display it, and X-33 `test_02` assigns policies to the first and last array entries. Reorder entire rows, preserve every per-study field, and keep the one-row-per-study policy join. Use eligibility and the dated charter for dispatch. On this snapshot SQL lists X-06, X-13, X-14, and X-30 in `active_frontier`, and only X-14 has `prerequisites_satisfied=1`. That flag alone cannot authorize a held run. [Ledger loader](/home/kmosoti/Projects/labs/violet/knowledge/build.py:51) · [Study-plan view](/home/kmosoti/Projects/labs/violet/knowledge/schema.sql:209) · [Multi-policy test](/home/kmosoti/Projects/labs/violet/experiments/X-33/test_kb_and_storage.py:134)

Keep all 41 rows in the historical `study_plan`, including X-36. Its `falsifies/scoped_only` event closed the conditional 2,000 ms training gate before GPU spend. Preserve that gate and the two historical prerequisite edges even when X-36 disappears from the active evidence graph. A collapsed prerequisite must never silently become permission to run its dependent. Keep the frozen prerequisite roster for eligibility and require a qualified result or an explicit, effective waiver.

## 3. One truth-maintenance contract

For each record \(v\), let \(R\) be the effective direct withdrawals and \(H(v)\) its family of effective support groups. For an ordinary relationship, let \(E(v)\) contain its two endpoints. For other records, \(E(v)\) is empty. Use

\[
L(v)=(v\notin R)\ \land\
       \bigwedge_{e\in E(v)}L(e)\ \land\
       \bigvee_{G\in H(v)}\ \bigwedge_{p\in G}L(p).
\]

1. **Normalize foundations at the database boundary.** An authorized foundation has `[[]]`. An explicitly derived record with no sufficient basis has `[]` and is non-live. A legacy record inserted without a declared support mode and with zero group rows receives the compatibility interpretation `[[]]`. As soon as explicit groups exist, they replace that fallback. Mark curated derived records explicitly so removing their last group cannot promote them to foundations. Report legacy/unreviewed roots separately from reviewed foundations. This preserves the bare `PREM-A` and `PREM-B` inserts without weakening Leonardo’s authority store. [Lean definition and diamond](/home/kmosoti/Projects/labs/violet/experiments/X-33/formal/LeonardoFormal/Withdrawal.lean:5) · [Rust store evaluator](/home/kmosoti/Projects/labs/violet/crates/leonardo-verify/src/support.rs:33)
2. **Compute exact closure.** Extract the finite-DAG evaluator in Rust from its store-specific SQL adapter. The store uses `target_id` and `withdrawals`. The KB uses `record_id`, the complete `records` domain, and `revoked_records`. Applying strict explicit-group semantics directly to the current KB leaves **64** live records. With compatibility normalization it gives **895**. Adding ordinary endpoint closure gives **893**. I also reproduced the depth defect on SQLite 3.51.2. A 12-link single-group chain collapsed completely. In a 12-level OR cascade the SQL view incorrectly left levels **8 through 12** live. [Current bounded view](/home/kmosoti/Projects/labs/violet/knowledge/schema.sql:233)
3. **Support stock SQLite readers after direct writes.** `test_04` uses an ordinary SQLite connection, inserts groups and lineage, commits, and immediately reads the views. A rebuild-only cache or a Rust function registered only by `xtask` fails that contract. One exact implementation is a SQL view that orders the dependency DAG and evaluates vertices in that order through a recursive state vector. I exercised that approach on the current corpus. A transactionally maintained equivalent is acceptable if direct inserts, updates, rollback, and reader parity pass the same tests. Reject cycles in the combined support and endpoint dependencies. [Direct-write diamond contract](/home/kmosoti/Projects/labs/violet/experiments/X-33/test_kb_and_storage.py:214)
4. **Separate ordinary edges from amendment events.** Apply endpoint liveness to all 209 ordinary edges and filter active citation, subject, and decision-evidence projections by their endpoints. Keep immutable lineage events readable and effective under their governance rules. Requiring the *target of a withdrawal* to remain live for the withdrawal to take effect creates a self-invalidating rule. Test fixtures also insert lineage actors/sources without corresponding `records` rows. Preserve that audit capability.
5. **Make review labels agree everywhere.** On directly unrevoked targets, zero surviving groups after loss gives `collapsed_support`. A surviving group alongside a lost one gives `surviving_alternate`. An effective contradiction or explicit stale status gives a contested/stale reason. Put ordinary `refines` events in `refined_records`, with a separate reason when the refinement actually challenges a specific proposition. Resolve notes from the same effective events used for classification. Have the Rust Atlas read or exactly reproduce the SQL review and frontier rows, including prerequisite satisfaction. Make `current_decisions` require both latest-in-chain and live support. [Review view](/home/kmosoti/Projects/labs/violet/knowledge/schema.sql:420) · [Atlas support calculation](/home/kmosoti/Projects/labs/violet/xtask/src/atlas/kb_data.rs:256)
6. **Version the curation itself.** Append a manifest-pinned curation shard with record dispositions, scoped display corrections, and versioned replacement support families. The present loader only adds groups. Adding a correct group alongside an erroneous old alternative leaves the error operative. Preserve both generations in audit, with one effective generation per target. Keep existing lineage sequence integers intact. Allocate this wave above 1,000 and leave fixture values 501, 502, and 901 free. Preserve atomic amendment/rebuild and cycle rollback. [Shard loader](/home/kmosoti/Projects/labs/violet/knowledge/build.py:114) · [Amendment contract](/home/kmosoti/Projects/labs/violet/experiments/X-33/test_kb_and_storage.py:323)

As a reproducible intermediate acceptance value, I applied the **52 explicit withdrawals in section 1** to the original record population with exact support evaluation and ordinary endpoint closure. The projection has **763 live and 151 collapsed**, including **80 collapsed ordinary edges**. It retains 57 analyses, 181 findings, 129 ordinary edges, 361 nodes, and 35 lineage events. This is the expected **disposition-only** intervention. Adding scoped successors and correcting support changes the final totals.

## 4. Minimum support and genuine corroboration

Use one group for premises that are jointly necessary. Add a second group only when it establishes the **same proposition** after removing the first acquisition. Record acquisition, cohort, candidate-output, evaluator, and protocol identities separately. A Markdown summary, result JSON, independent regrade, and checksum can all improve confidence in one experiment while sharing the same observations.

**Ground the 23 missing analysis bases as follows.** `ATT-*` below designates the acquisition whose exact aggregate receipt must be exposed as a pinned source record. Attempt IDs themselves are outside the `records` foreign-key domain. Reuse an existing source only after matching its content and endpoint. For example, the X-01 Burn/Candle build receipts cannot establish warmed device timing.

| Analyses, by study | Minimum acquisition or finding |
|---|---|
| X-00, X-01, X-02 | `V-FEDORA-UNATTENDED-GPU`; `ATT-X01-V2` backend-selection comparison; `ATT-X02-CAP` capacity-matched audit, respectively |
| X-03, X-04 | One source identity for the shared `capacity-matched-heldout-v1/score.json`, with distinct planning and editing endpoints. Use the timing witness for the deadline-specific claim. |
| X-05, X-07 | `V-X05-RELEASE`; `V-X07-HANDOFF` |
| X-09, X-10, X-11, X-12 | Aggregate receipts of `ATT-X09-SCOPED`, `ATT-X10-CAUSAL`, `ATT-X11-INCOMPLETE`; `V-X12-RESULT` |
| X-13 witness, X-14 | `F-91` grounded in `V-X13-COUNTEREXAMPLE-HEADROOM`; `F-24 ∧ F-29` for the X-14 sentence that reports both real-query and synthetic panels |
| X-21, X-22, X-23, X-24 | `V-LOCAL-REPLAY` for the timed run; `ATT-X22-MULTIPLE` for the 16 classifications; `ATT-X23-COMPOSITE` for the 32-case comparison; `ATT-X24-SURGERY` for the 37-case intervention |
| X-25, X-26, X-27, X-28 | `V-X25-WSP-RESULT`; `ATT-X26-MODULES` with `V-MODULE-EVALUATION` for the quality clause where needed; `V-CAP-FAMILY`; `V-X28-CHARTER` for preregistration, with `V-X28-ATLAS` for the seven-layer synthesis |
| X-30, X-31 | `V-X30-ACTION-DIAGNOSTIC ∧ V-X30-PAIR-READOUT` for the present compound X-30 summary, preferably split by comparator; `V-X31-SCORES` for X-31 |

The receipt gap depends on the join being counted. **Eight** studies have no ledger evidence path matching any source URL: X-03, X-04, X-09, X-10, X-11, X-15, X-16, and X-24. X-03/04 share a path. X-15 and X-16 escaped the preliminary count because they already have support groups pointing to literature. Across all 83 attempts, only ten attempt receipt paths exactly match a source URL. A path mismatch is a triage signal, not evidence that an experiment is missing.

**Repair existing bases before scoring coverage.**

- Replace `{F-67,F-68}` for `AN-X06-TRAJECTORY` with the exact `V-X06-TRAJECTORIES` acquisition. `F-68` concerns phase dynamics. Replace `F-31`, `F-32`, and `F-36` as empirical bases for X-15, X-16, and X-20 with the `ATT-X15-DEV` receipt, `ATT-X16-V11-DEV` receipt, and `V-X20-FEEDBACK` respectively. Keep the literature citations as motivation. Ground `F-104`, `F-62`, `F-65`, `F-63`, and `F-69` in their actual acquisitions before using them as premises.
- Replace both alternatives of `AN-X32-VIDEO-TRANSFER` with `{V-X32-RESULTS}` for the aggregate 2/24, 2/24, 17/24 comparison and 0/11 fresh claims. `F-169` measures a same-time contradiction probe. `F-173` measures 11/16 hosted versus 0/16 local extraction slots. **Neither supports the encoded transfer estimand.** For the precisely worded `AN-X32-SOURCE-SUPPORT-COUNTEREXAMPLE`, `{F-169}` suffices. Keep the old `{F-168,F-169}` family in audit. The fixture supersession of `F-168` must still work and roll back a reciprocal cycle. [X-32 aggregate](/home/kmosoti/Projects/labs/violet/experiments/X-32/result.md:46)
- Keep `C-004 ← {S-P06}`. For the existential reading of `C-012`, either `{S-T03}` or `{S-T04}` documents a possible mechanism. The statement that *both* mechanisms are documented needs both. These are same-publisher documentary alternatives. Neither branch supplies current-boot Fedora qualification.
- Keep the full X-33 assertion conjunctive across formal and executed system evidence. X-34 dev and confirm jointly ground the recorded two-cohort X-36 closure and share a result artifact. X-38 reuses the X-34 benchmark at different deadlines. X-35, X-37, and X-39 reuse the confirm corpus across different candidates. Witness versus Direct changed the respective overall rates by +25.00, +6.25, and 0.00 points. Preserve all three candidate-specific effects. X-39’s overall and coverage gains also share candidate outputs.
- Attach the eight isolated preregistrations through `governs_protocol` and the X-00 matrix through `attests_result`. `S-T06` can remain an indexed reference without a fabricated dependent. Preserve all 68 raw source kinds. Normalize them on separate axes for artifact role, provenance, and verification status.

**Ground the six current decisions clause by clause.** Preserve adoption as a dated event and distinguish it from the empirical grounds for continuing the policy.

| Decision | Necessary grounds for the operative clause |
|---|---|
| `V-D-CLEANUP-COMPILE` | `F-148 ∧ F-149` for using compiled histories as audit evidence. Add `F-150` for the specific error-detection extension. |
| `V-D-WEIGHTS-PARENT` | `F-151` under the registered retention rule. |
| `V-D-WEIGHTS-RETAIN-NATIVE` | `F-153` for incumbent selection. `F-154` qualifies the interpretation. |
| `V-D-PUSHT-FIXED-GEOMETRY` | `F-164 ∧ V-X30-GEOMETRY-REPLICATION-PROTOCOL`. Ground the separately retained forecast/pose observations in `F-155` and `F-159`. |
| `V-D-X32-KEEP-ELIGIBLE-CONTEXT` | `F-169`, `F-173`, `F-176`, and `F-179` support the semantic gate, hosted extraction reference, BM25 selector, and full-context clause respectively. The complete policy requires all four clauses. |
| `V-D-X40-ASTRA-CHARTER` | `V-X40-CHARTER` establishes the adopted ordering. Attach `F-180`, `F-181`, `F-182`, and the frozen X-39 baseline to the rationale clauses they actually support. Leave X-41 performance unknown. |

**Two diamonds are defensible at narrower scopes.** First, `F-143` from CleanUp and `F-169` from X-32 each establish that an admitted candidate can disagree with its independent semantic reference. Either experiment supplies a counterexample to sufficiency, with different data and checkers. Second, `V-LOCAL-REPLAY` and `V-LOCAL-REPLAY-TERRA` separately establish that the two public good controls match and the two bad controls mismatch. That is an execution-replication diamond with shared fixtures. The full `F-37` sentence reports *both* memory peaks and needs both runs. Likewise, `F-05` directly bears on the one-step/planning guarantee, while X-30 corroborates the broader proxy-versus-task distinction. It uses a different proxy. Do not manufacture a diamond for the narrower `C-002` estimand.

## 5. Frozen `xtask kb-audit` experiment

Run the audit as a pure-Rust 1.100.0, edition-2024 offline tool against immutable database inputs. Freeze the query set, relevance judgments, successor crosswalk, and acceptance thresholds before generating candidate rankings. Use only public metadata, aggregate receipts, and synthetic fixtures. Preserve old search bodies in the historical projection.

| Experiment | Exact comparison and measurements | Acceptance |
|---|---|---|
| **A. Structural ablation** | Run baseline, ordering only, direct dispositions only, exact closure only, endpoint closure, corrected support, search-body changes, and all changes together. Emit sorted ID sets and per-kind transitions. Compare the Rust evaluator, stock SQL views, CLI, and Atlas. | Original 914 IDs audit-retrievable, one FTS row per original record, zero unexplained membership differences. Ordering alone changes zero liveness bits. Exact normalized closure gives 895 on the original. Endpoint-only gives 893. Section 1 plus endpoints gives 763 before adding successor records. |
| **B. Exact-ID retrieval** | Issue each of the 914 original IDs in active and `--include-superseded` mode. Score direct-hit rank, live/revoked label, successor navigation, and accidental substitution of a mentioning row. Include `F-168`, `F-173`, `C-002`, and `V-D-WEIGHTS-READOUT` as named sentinels. | Historical exact ID rank 1 for every original. Active exact ID rank 1 for every live record. Zero withdrawn records returned as live. Historical events mentioning an ID must be distinguishable from the record itself. |
| **C. Natural-language retrieval** | Freeze three queries per intent for these twelve intents: current GPU cap, old driver refusal, backend choice, planner deficit, masked equal-deadline deficit, X-06 learned-energy outcome, X-13 integration gate, X-14 retrieval evidence, X-29 invalid memory comparison, X-30 placement comparator, X-32 semantic support, X-39/X-41 charter. Use an exact term, a paraphrase, and a query containing the retired interpretation. Judge at ranks 1, 5, and 10. Record nDCG@5, reciprocal rank, recall of a sufficient evidence set, obsolete-authority hits, and scoped-negative recall. Run active and historical modes separately. | Zero obsolete authorities presented as current in the top five. Each negative-control intent retains a sufficient negative witness in the top five. Require a strict decrease in obsolete-authority hits and no decrease in macro sufficient-evidence recall. Publish paired per-intent deltas and query-cluster uncertainty, including ties and losses. |
| **D. Search implementation and text** | Hold queries and tokenizer fixed. Cross eligibility filtering before/after `LIMIT` with old/corrected bodies. Add a synthetic corpus with more than 200 higher-ranked withdrawn matches and one lower-ranked live match. Test null statistics, exact IDs, verdict polarity, old policy units, and approved historical qualifiers. Measure true suppressed count over all matches. | The live match always returns. Counts are exact. No SQL null becomes numeric zero. No historical policy supplies a present hardware limit. Apply stable BM25/ID ordering within each arm and report whether active-only corpus statistics changed. |
| **E. Premise and epoch withdrawal** | For every live premise, withdraw it singly. For every multiple-group target, withdraw each branch, all branches, then each shared acquisition/evaluator root. Remove each source cohort, each of the six historical shards, and each sequencing epoch in turn by marking its evidence unavailable in memory. Retain identities and amendment history. Record direct loss, induced loss, surviving alternatives, minimal cuts, lost decisions, dangling relationships, and protected negative witnesses. | Exact agreement with an independent topological oracle. Monotonicity and idempotence hold. An independent branch survives its sibling’s loss. A shared-root cut defeats all branches depending on it. Removing an epoch cannot erase the historical explanation of the removal. |
| **F. Contract and consumer replay** | Exercise bare zero-group foundations, explicit `[[]]`, explicit unsupported `[]`, mixed AND/OR, 7/8/12/64 alternative barriers, long single-group chains, endpoint loss, contradictory versus refining events, amendment rollback, and shuffled insertion order. Recheck all 54 prerequisites, all 41 policy joins, and frontend eligibility. For Obsidian include `[[note]]`, `[[path#heading\|alias]]`, fenced and inline code, escaped delimiters, `$[[\,]]$`, and `[[1,2],[-1,0]]`. | X-33 contracts pass unmodified. SQL, CLI, and Atlas agree on IDs, review reasons, and support counts after committed direct writes. Genuine note links survive parsing and the two mathematical examples produce zero unresolved links. |

There are already discriminating baseline observations for these experiments. Searching `"4096 MiB"` returns `HW-BUDGET` and `D-004`. Searching `"No implementation"` returns `R-NO-CODE`. Searching `"F-168"` returns no FTS hit, even though the finding is live. All 182 finding bodies and all 16 claim bodies omit their own ID, and the FTS `id` column is unindexed. `AN-X28-CHARTER` renders `delta=0 CI95=[0,0] p=0` for absent statistics because SQLite `printf` formats null before the outer `coalesce`. `workflow/kb search` constructs an active SQL clause but filters in Python after fetching at most `max(limit,200)` matches. Each defect has a separate test above. [FTS construction](/home/kmosoti/Projects/labs/violet/knowledge/build.py:375) · [Search ranking and filtering](/home/kmosoti/Projects/labs/violet/workflow/kb:290) · [Wikilink scanner](/home/kmosoti/Projects/labs/violet/xtask/src/atlas/obsidian_parse.rs:169)

For the support experiment, the original graph gives **893 live after withdrawing `F-169` alone, 894 after `F-173` alone, and 891 after both**. That apparent diamond is a measurable indexing error. After repair, the X-32 transfer comparison must survive all three interventions and must lose support when its actual transfer acquisition is withdrawn. This is the clearest single acceptance test for whether Violet’s revised graph tracks evidence.

Record the input commit, per-input hashes, code and evaluator revisions, fixture and judgment hashes, SQLite version, complete ranked IDs, per-query outcomes, closure diffs, timing boundaries, and failures. Flag incomplete historical provenance explicitly. Of 83 attempts, 19 lack a full 40-hex Git ID, five lack a full input SHA-256, and seven lack a full evaluator SHA-256 in their designated fields. Preserve those observations without inventing pins. The measured results above establish the baseline, the structural counterfactuals, and the depth failure. Retrieval gains and the final curated graph remain outcomes for the implementation to demonstrate.

---

## Round 2 — Independent Verification & Required Revisions

- **Reviewer Model:** `gpt-6.2-astra` (`model_reasoning_effort="xhigh"`, `sandbox=read-only`)
- **Codex Session:** `01a213e9-d72e-7e52-833c-4348cb98838f`
- **Custody Attestation:** Zero `prompts_confirm.json` or per-item `confirm` prose accessed.

**Round 2 PI verdict — revisions required.** I withhold sign-off on `study/leonardo-v0` and advancement to X-41. The 52 withdrawals, canonical sequence, and X-32 transfer repair pass independent verification. Experiment C fails its frozen negative-witness criterion, and two KB records already attribute a Round 2 approval that the cited colloquium does not contain. The Rust `kb-audit --check` reproduced both receipts byte-for-byte. Its `all_passed` calculation omits Experiment C. [Round 1 acceptance criteria](/home/kmosoti/Projects/labs/violet/experiments/X-40/astra-kb-colloquium.md:145) · [Implemented gates](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/mod.rs:110)

### Verified results

| Check | Independent result |
|---|---|
| Dispositions and history | Exactly the specified **52** targets were withdrawn at sequences **1001–1052**. All **56** explicitly protected records and family members remain live. Historical exact-ID retrieval scored **914/914** at rank 1. Active retrieval scored **763/763** for surviving original IDs, with **0** withdrawn-ID leaks. |
| Sequence and closure | Ledger and SQLite match all **41** canonical positions and **54** prerequisites, with **0** backward edges. X-36 remains at position **35** in `study_plan` and collapses with both named prerequisite edges. On the original 914 records, the live counts were **895 → 893 → 763**. The curated DB has **1,017** records, **866 live**, **151 collapsed**, including **80 ordinary edges**. |
| Support and review | **127** effective groups, **11** superseded groups, **95** explicitly derived records, **33** refinement rows, and **0** unresolved review rows. All **61** live analyses, including the four named successors, all **6** current decisions, and both live claims have nonempty surviving support. A separate topological evaluator agreed with stock SQLite on the snapshot, **107/107** single-premise cuts, and all four tested paired cuts. The original `test_04` assertions passed using an in-memory database copy. |
| Counterfactuals and search | `AN-X32-VIDEO-TRANSFER` survived withdrawal of `F-169`, `F-173`, and both together. Removing `V-X32-RESULTS` collapsed it. All three named diamonds survived either branch cut and collapsed on the joint cut. All **9** protocol/matrix links are live, **0** local sources are orphaned, and `S-T06` remains unforced. The actual CLI returned the live hit ranked **251st** before filtering and counted exactly **250** suppressed matches. |

### Corrections required for sign-off

1. **Make the retrieval gate enforce the frozen criterion.** Against the actual Round 1 database, I reproduced obsolete hits **7 → 0**, reported sufficient recall@5 **0.3889 → 0.5000**, nDCG@5 **0.1772 → 0.1946**, and reported scoped-negative recall@5 **0.3333 → 0.4167**. The scorer awards six queries automatic negative-witness credit because their intents have no designated negative. Among the 30 applicable queries, witness hits were **6/30 → 9/30**. Planner deficit, X-06 learned energy, X-13 integration, and X-14 retrieval each scored **0/3**. The sufficient-recall metric also credits any listed ID, including broad study records. Freeze proposition-level sufficient sets, including the actual X-06 learned comparison `F-86`; retain this failed run; and publish active and historical rankings, per-query witnesses, and intent-cluster uncertainty. Use the pinned baseline DB directly. Its reconstructed substitute differs in **53** search bodies and changes two query rankings, although these aggregates agree. [Retrieval judgments](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/retrieval.rs:42) · [Scoring](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/retrieval.rs:184) · [Baseline reconstruction](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/retrieval.rs:225)

2. **Correct what active readers actually see.** Five X-39 empirical comparisons still appear as `bounded_proof`. X-04 attaches the ordinary-behavior interval to the equal-deadline estimate, then quotes a different interval in its correction. X-17 displays lower bounds of **−0.583333** and **+0.439** for an apparently single contrast. X-30 still opens with “C-002 confirmed.” Give each endpoint and comparator one sourced effective value across SQL, search, CLI, and Atlas. Keep unavailable bounds null and preserve the imported text in history. Bind `F-183` to a separately pinned v3 policy authority, preserve the v1 revision, and link the surviving clauses of `D-002`, `D-007`, and `D-008` to their controlling specifications. [Measurement overlays](/home/kmosoti/Projects/labs/violet/knowledge/records/wave5_kb_curation.json:2210) · [X-04 aggregate results](/home/kmosoti/Projects/labs/violet/experiments/model-comparisons/README.md:81) · [Stratum assignment](/home/kmosoti/Projects/labs/violet/knowledge/schema.sql:499)

3. **Make the support groups sufficient for the published sentences.** Either branch supports an existential counterexample in `F-185`, while its current sentence asserts observations in **both** domains. Either X-21 replay supports verdict parity, while the **2.116 s** timing belongs to one run and `F-37`’s two memory peaks require both. Split those propositions. Give `AN-X32-SOURCE-SUPPORT-COUNTEREXAMPLE` its specified `{F-169}` basis. Ground `F-182`’s four empirical clauses in their acquisitions and the PushT decision’s retained forecast and pose clauses in `F-155` and `F-159`. The `C-012` diamond passes at its stated vendor-documentation scope. [Round 1 grounding register](/home/kmosoti/Projects/labs/violet/experiments/X-40/astra-kb-colloquium.md:125) · [F-185 wording](/home/kmosoti/Projects/labs/violet/knowledge/review.json:4788) · [F-182 premises](/home/kmosoti/Projects/labs/violet/knowledge/records/wave5_kb_curation.json:1685)

4. **Complete the acceptance replay and correct the approval record.** A stock SQLite direct write committed a combined support/endpoint cycle in an in-memory fixture. The builder checks cycles, and the SQL topological walk also has a **4,096** depth cutoff. Enforce the direct-write DAG contract and verify exact closure beyond that cutoff. Complete A’s intervention and ID diffs, B’s successor checks, D’s filtering/body comparison, E’s shared-root, six-shard and epoch cuts, and F’s direct-write consumer and rollback replay. Bind the verdict to those results and record the evaluator, fixture, judgment, and input revisions. Correct the premature approval in `AN-X40-KB-EPISTEMIC-ABLATION` and `V-X40-ASTRA-KB-COLLOQUIUM`. All **83** historical attempt rows matched the baseline; preserve the **19** incomplete Git IDs, **5** incomplete input hashes, and **7** incomplete evaluator hashes. [SQL depth cutoff](/home/kmosoti/Projects/labs/violet/knowledge/schema.sql:288) · [Experiment coverage](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/experiments.rs:179) · [Analysis approval claim](/home/kmosoti/Projects/labs/violet/knowledge/records/wave5_kb_curation.json:70) · [Source approval claim](/home/kmosoti/Projects/labs/violet/knowledge/review.json:2228)

**Review identity.** Baseline commit `442bd0258dda0c5ffdb96ea263705ec8b80e5ce5`. Curated SQLite SHA-256 `a7e48e98f9c7f76fe369653102c1ccd04dfce420b1b191d446adeea867f3a1b7`. Audit input fingerprint `7636d2e6d35a9279acf6ae015e1821ae1b49a4b92d76f73446f94d1f5520b5f6`. Curation shard SHA-256 `00797bed9d6a9b6fed266dd8e63a86e92f7cae2e57c1eb941dc133d75b34e3b9`. All seven shard hashes matched the manifest. The review was read-only and accessed zero confirm prompt files or per-item confirm prose.

---

## Round 3 — Independent Verification & Counterexample Audit

- **Reviewer Model:** `gpt-6.2-astra` (`model_reasoning_effort="xhigh"`, `sandbox=read-only`)
- **Codex Session:** `01a2141a-64c1-7d00-b760-149d86a18e1f`
- **Custody Attestation:** Zero `prompts_confirm.json` or per-item `confirm` prose accessed.

# Round 3 PI verdict — REVISIONS REQUIRED

**Keep X-41 gated.** The curated database reproduces the reported retrieval scores, and the 4,200-level cascade passes an independent closure check. Three counterexamples prevent sign-off on `study/leonardo-v0`: the X-14 gate credits a different proposition from its frozen negative witness, active readers still pair two estimates with the wrong comparator labels, and stock SQLite accepts a committed support/endpoint cycle. The bookmark itself still points to baseline commit `442bd0258dda0c5ffdb96ea263705ec8b80e5ce5`. The curated results below describe the working-tree files identified by hash. [Round 2 decision and acceptance criteria](/home/kmosoti/Projects/labs/violet/experiments/X-40/astra-kb-colloquium.md:181)

## 1. Retrieval gate — revisions required

I reproduced all four reported retrieval arms against the pinned baseline and curated databases. The actual CLI matched **36/36 curated active** and **36/36 curated historical** top-five traces. The scorer now excludes the six inapplicable queries from negative recall, includes Experiment C in `all_passed`, and reports intent-cluster uncertainty. The failed Round 1 JSON and Markdown remain available. [Current receipt](/home/kmosoti/Projects/labs/violet/experiments/X-40/kb-ablation-audit.md) · [Retained Round 1 receipt](/home/kmosoti/Projects/labs/violet/experiments/X-40/runs/kb-ablation-audit-r1-failed.md)

| Active retrieval metric | Pinned baseline | Curated |
|---|---:|---:|
| Obsolete-authority hits at 5 | 14 | 0 |
| Reported sufficient-evidence hits at 5 | 16/36 | 24/36 |
| nDCG at 5 | 0.2062 | 0.3297 |
| Reported negative-witness hits at 5 | 12/30 | 18/30 |

**X-14 still scores 0/3 for the frozen witness `F-25`.** The later failed development gate, `F-79`, also appears in 0/3. Both reported X-14 successes come from newly crediting `AN-X14-RETRIEVAL`, which describes the 8/10 versus 4/10 pilot and the 24/24 synthetic tie. It was already in both baseline top fives. Rescoring the same curated rankings with the archived negative judgments gives **14/30 hits across 8/10 intents**. Adding the explicitly requested learned-energy finding `F-86` gives **15/30 across 9/10 intents**. `F-86` genuinely reaches rank 5 on one X-06 query. The current scorer also accepts exact enumeration for a learned-energy question and ordinary behavioral success for an equal-deadline question. The receipt omits the baseline-historical per-query rankings and ranks 6–10 in every arm. [Frozen endpoint distinctions](/home/kmosoti/Projects/labs/violet/experiments/X-40/astra-kb-colloquium.md:56) · [Current judgments](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/intents.rs:80) · [Scoring and trace output](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/retrieval.rs:85)

## 2. Active reader projections — revisions required

SQL and `workflow/kb brief` agree on **1,032 records, 880 live, 152 collapsed, 142 effective support groups, and zero `needs_review` rows**. There are exactly **7** `bounded_proof` rows. The five identified X-39 comparisons moved to two `promoted_capability` and three `scoped_empirical` rows. The X-04 equal-deadline result now has delta **−13.34 pp** and two SQL `NULL` bounds. Its ordinary-behavior successor carries **−12.43 pp** and the interval **[−13.40, −11.26] pp**. [Strata view](/home/kmosoti/Projects/labs/violet/knowledge/schema.sql:698) · [X-04 aggregate measurements](/home/kmosoti/Projects/labs/violet/experiments/model-comparisons/README.md:83)

| Record | Verified measurement | What active readers receive |
|---|---|---|
| `AN-X17-JEPA-NEARMISS` | Sparse-probe delta −0.536458, lower bound −0.583333, upper bound `NULL`. Reconstruction has a separate zero-delta row. | SQL, FTS, and CLI still label the control `reconstruct_and_sparse`. |
| `AN-X30-LEWM-C002` | +0.00812444 versus fixed geometry. The calibrated comparison is −0.0018. The privileged endpoint is 0.256 versus 0.321. | The corrected opening describes fixed geometry, but SQL, FTS, and CLI still label the control `pixel_and_calibrated_geometry`. |

The Rust Atlas loader takes those same `control_arm` values from `effective_analyses`. The deployed Atlas has a separate, directly observed discrepancy: its embedded header still reports **914 total, 895 live**, at `442bd025`. The raw X-30 analysis preserves the historical “C-002 confirmed” wording, but CLI `--include-superseded` returns the corrected FTS body for that ID just as active search does. [Effective analysis projection](/home/kmosoti/Projects/labs/violet/knowledge/schema.sql:232) · [Rust Atlas loader](/home/kmosoti/Projects/labs/violet/xtask/src/atlas/kb_data.rs:201) · [Deployed Atlas](/data/violet/atlas/index.html) · [X-30 paired measurements](/home/kmosoti/Projects/labs/violet/experiments/X-30/pusht/pair-readout-result.md:24)

`F-183` now requires the separately pinned `V-POLICY-V3`. Its bytes match the v3 policy at the baseline commit. The reconstructed v1 entry preserves the 4 GB RAM and 2 GB VRAM limits, but changes the historical `gpu_qualification` value from `open` at commit `3ba035495809e64a8aafe184c63fb12cc89eb064` to `unqualified v1 bring-up limit readback`. The decision crosswalks exist as `D-002 → F-184`, `D-007 → F-186`, and `D-008 → F-187`. `F-186` points to two research papers and the X-09 execution receipt; its listed grounds still lack the controlling assurance specification requested in Round 2. [Pinned v3 policy](/home/kmosoti/Projects/labs/violet/knowledge/policy-v3.json) · [Historical policy entry](/home/kmosoti/Projects/labs/violet/workflow/policy.json:15) · [Decision crosswalks](/home/kmosoti/Projects/labs/violet/knowledge/records/wave5_kb_curation.json)

## 3. Proposition-level support — group repairs verified; X-21 publication still needs correction

Independent withdrawals verified the requested support behavior. Either `F-143` or `F-169` sustains the existential `F-185`. Either replay sustains X-21 verdict parity, while withdrawing either replay collapses `F-37`, whose sentence reports both memory peaks. The X-32 source-support counterexample now depends on `{F-169}`. X-32 transfer survives withdrawal of `F-169`, `F-173`, or both, and collapses on withdrawal of `V-X32-RESULTS`. The four empirical acquisitions are present conjunctively for `F-182`. The PushT decision requires `F-155`, `F-159`, `F-164`, and the replication protocol. The `C-012` alternatives work at their existential vendor-documentation scope. [Curated groups and members](/home/kmosoti/Projects/labs/violet/knowledge/records/wave5_kb_curation.json:2193)

One published measurement still exceeds its support. The public X-21 receipt records **2.116009 seconds of elapsed worker time**. `AN-X21-PUBLIC-RUN-TIMING` stores `2.116` as a **`point_delta` against `negative_control`**. After I withdrew the public receipt in memory, the timing record correctly collapsed, yet the surviving parity record’s active FTS body still displayed “2.116 s.” Publish elapsed time as a single-run observation and leave the common parity proposition free of that value. [Public timing receipt](/home/kmosoti/Projects/labs/violet/experiments/local-benchmarks/runs/public-replay-20261118/verification.json:11) · [Timing record](/home/kmosoti/Projects/labs/violet/knowledge/records/wave5_kb_curation.json:134) · [Parity overlay](/home/kmosoti/Projects/labs/violet/knowledge/records/wave5_kb_curation.json:2543)

## 4. Direct writes, A–F replay, and approval integrity — revisions required

**Stock SQLite 3.51.2 committed a mixed dependency cycle with foreign keys enabled.** Updating `superseded_support_groups.group_id` reactivated a hidden group whose member was an edge incident on the group’s target. The cycle survived `COMMIT`. A second reproduction inserted the member before its group with deferred foreign keys; it committed with a clean `foreign_key_check`. The ordinary insert-order guards worked. The supersession table guards `DELETE` and leaves the `UPDATE` path open. Separately, withdrawing the valid text ID `x\ny` falsely collapsed records `x` and `y` and left its dependent live. [Dependency triggers](/home/kmosoti/Projects/labs/violet/knowledge/schema.sql:280) · [Closure state encoding](/home/kmosoti/Projects/labs/violet/knowledge/schema.sql:478)

| Experiment | Independent verification |
|---|---|
| A — structural | Original live counts reproduced at **895 → 893 → 763**. All 52 withdrawals occupy sequences 1001–1052. Stages 1, 2, 4, and 8 reuse one precomputed closure, so their identical output does not verify the interventions separately. [A implementation](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_abd.rs:39) |
| B — exact ID | **914/914** historical rank 1, **763/763** surviving original IDs active rank 1, **0** withdrawn leaks, **52/52** with live navigation. The automated successor test accepts any live lineage source; its mentioning-row check is tautological. [B implementation](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_abd.rs:150) |
| C — retrieval | All four numerical arms reproduced. The frozen X-14 witness failed as detailed above. |
| D — search | The synthetic sole live result ranked **251st** and early filtering returned it with **250** suppressed. Holding conjunctive matching and ordering fixed gave identical top tens on **36/36** real queries before versus after filtering. Enabling the audit’s disjunctive fallback changed **28/36** top fives. The reported 0.5000 → 0.6667 difference cannot establish the effect of filter placement. [Factorial implementation](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_abd.rs:208) |
| E — withdrawal | Independent SQL and topological evaluation agreed on **123/123** single-premise cuts, all four multi-group targets, and all six historical-shard cuts. The audit omits the shared `V-X30-PAIR-READOUT` cut for `AN-X30-LEWM-C002`; that cut independently collapsed the target. It emits `lineage_records_intact: true` as a constant for every shard and epoch. [Cut selection](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_ef.rs:56) · [Slice reporting](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_ef.rs:305) |
| F — contracts and readers | Exact collapsed-ID sets matched through **4,200 two-group levels**, terminal edge loss, and rollback. All **41** ledger positions and **54** prerequisites matched, with zero backward edges. On the audit’s committed direct-write fixture, SQL exposed `DW-PB` and `DW-V` as live, but the Atlas record-list query returned **none of the three inserted IDs**. Its inner join requires an FTS row. The parity gate compares counts and misses this discrepancy. [Parity check](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_abd.rs:113) · [Atlas record-list query](/home/kmosoti/Projects/labs/violet/xtask/src/atlas/kb_data.rs:288) |

The premature Round 2 approval wording **was removed** from both named X-40 records. All **83 historical attempt rows** and **1,298 metric cells** matched the baseline in both directions. The incomplete historical Git, input, and evaluator pins remain **19, 5, and 7**. Those preserved historical gaps are non-blocking. The current `all_passed` calculation still omits several reported outcomes, including E’s oracle and slice checks. [Verdict calculation](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/mod.rs:154)

## Verified identities and execution limits

| SHA-256 identity | Independently verified value |
|---|---|
| `baseline_db_sha256` | `ca771511290500233d943727f5a36b50251c549417615ac00403b34824733d76` |
| Curated `knowledge/violet.sqlite3` | `7788380306938e2b130412109bc7b1ed2e6c9395fdb84651d61c28a081ff669e` |
| `inputs_sha256` — 445 path/digest pairs | `281ade78de8e1a7548cc75c4e7d607bfd9e0031f4681ae937513ae46dd736b27` |
| `code_sha256` — 13 files | `24e4188ee0cf24ee61b5a1b78c50edf04b82a4be831b06c9b6872116bfa81120` |
| `judgments_sha256` — 12 serialized intent specifications | `9a9d743a14335d36dfb15cbd53e7a89cbd503d877e072e2bd63eeef3ad74282d` |
| `knowledge/policy-v3.json` | `784c22fa7acf4c6d3b26165c3a145ae14b6c9e8361d02a1544a14676bfc1d6d9` |
| `knowledge/records/manifest.json` | `303fe08ff98cfadb9459be9a5720cadcd06e55c0db1c8bda65fdc9fa5711d5b1` |

All seven shard sizes and digests matched the manifest. The first six also matched their bytes at the baseline commit. [Shard manifest](/home/kmosoti/Projects/labs/violet/knowledge/records/manifest.json)

| Shard | SHA-256 |
|---|---|
| `epoch1_backfill.json` | `181487916c495fea4807d3f6d9b75bcbc89e71809c003383ace4258b7adb4b70` |
| `wave1_x33_x34_x36.json` | `18591c373557241e3a04f4a5aa8cfff9cbcdd4321ba64f385da59bbf5d0390b8` |
| `wave2_x35.json` | `8b0421b6fa21714e51e741a4673de850835954c78ddecb7ecfd17216a436c579` |
| `wave3_x37_x38.json` | `4303906ff99c76616e7bb55da8526753e94b29c150dd293d66f9d54845da74fc` |
| `wave4_x39.json` | `5dac7206759b52ccdf2a8d7f20884eb58d3a262b2a08203b96881aaec95e475d` |
| `wave5_x40.json` | `5455e518bb09c57cd232a89e55ff35a04ebf08bc5518feda369f1f103c623339` |
| `wave5_kb_curation.json` | `9bd890f54ce0dc6cd54019ea8d7ea3071109ef7c2c00a283d6a3ee07fee52080` |

`python3 -B knowledge/build.py --check` passed. The full Rust `kb-audit --check` reached its fixed `/tmp` database copy and stopped on the read-only filesystem. The unmodified X-33 suite likewise stopped during temporary-directory setup. I ran the original assertions for X-33 cases **01–04** with in-memory database or policy fixtures; all four passed. A fresh byte-for-byte Rust receipt replay and a full X-33 suite pass remain unverified in this session. [Rust temporary-copy path](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_ef.rs:214) · [X-33 fixture setup](/home/kmosoti/Projects/labs/violet/experiments/X-33/test_kb_and_storage.py:28)

**Custody attestation.** This review accessed zero `prompts_confirm.json` files and zero per-item confirm split or prompt prose in either the checkout or `/data/violet`. All experimental writes were confined to memory. No tracked files or bookmarks were modified.

---

## Round 4 — Independent Verification & Final Counterexample Audit

- **Reviewer Model:** `gpt-6.2-astra` (`model_reasoning_effort="xhigh"`, `sandbox=read-only`)
- **Codex Session:** `01a21442-5a26-7710-9745-81bd84b6ef0d`
- **Custody Attestation:** Zero `prompts_confirm.json` or per-item `confirm` prose accessed.

# Round 4 PI verdict — **REVISIONS REQUIRED**

**Keep X-41 gated.** The deployed Atlas matches `study/leonardo-v0`, the corrected analysis fields reach readers, and the 4,200-level closure passes. Both required check commands also pass. Independent replay still found discrepancies in Experiment D’s attribution, Experiment B’s sentinel test, and consumer behavior after direct writes.

### Findings that prevent sign-off

| Finding | Round 4 evidence |
|---|---|
| **Experiment D changes more than the search bodies.** | The reported **15 → 24 of 36** sufficient hits changes the corpus and eligibility along with the text. The active sets share 763 IDs, with 132 removed and 117 added. Holding the 1,032 documents and 880 eligible IDs fixed, changing the 36 corrected bodies produced **21 → 24 of 36**, with **zero obsolete hits in both arms**. Filter placement changed neither controlled result. The receipt should distinguish the body effect from the full curation effect. [Factorial implementation](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_abd.rs:244) |
| **Experiment B’s sentinel can pass after all mentions disappear.** | All **52/52** expected withdrawal-to-successor pairs exist. Yet removing every nonexact result left **4/4** sentinel predicates green, including `C-002`, which lost four historical and five active mentions. The navigation query also admits two `scoped_only` relations. Check expected mention IDs, record kinds, and withdrawal dispositions explicitly. [Sentinel and successor checks](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_abd.rs:155) |
| **Direct-write consumer parity fails.** | On Experiment F’s committed in-memory fixture, SQL and `kb brief` counted **1,035 total / 882 live**. The legacy `workflow/kb atlas` renderer listed **1,032 / 880**, omitting `DW-PA`, `DW-PB`, and `DW-V`. The Rust loader’s `LEFT JOIN search` is correct. The legacy renderer still uses an inner join, and the gate checks CLI counts without comparing its rendered ID sets. [CLI renderer](/home/kmosoti/Projects/labs/violet/workflow/kb:926) · [Parity gate](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_abd.rs:128) |
| **The schema admits records without identities.** | Stock SQLite 3.51.2 committed two `records` rows with `NULL` IDs. Both appeared in `live_records`, and integrity and foreign-key checks passed. The Rust loader requires a string ID. The deployed database contains zero such rows. [Record definition](/home/kmosoti/Projects/labs/violet/knowledge/schema.sql:4) · [Rust reader](/home/kmosoti/Projects/labs/violet/xtask/src/atlas/kb_data.rs:154) |
| **The receipt overstates verification coverage.** | Experiment A’s overlay stage copies the stage-4 closure when any body differs. Experiment E reports the X-30 shared-root outcome, but `all_passed` does not require it. The stored receipt also omits the producing Git commit and curated database byte hash. Both identities were independently verified below. [Stage A](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_abd.rs:76) · [Gate calculation](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/mod.rs:163) · [Receipt fields](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/report.rs:8) |

### Verified repairs

- **Deployment and projections.** The [deployed Atlas](/data/violet/atlas/index.html) embeds the requested commit, has **1,032 total / 880 live**, zero duplicate IDs, `needs_review=[]`, and zero differences from either SQLite ID set. SQL, FTS, CLI, and Atlas agree on `sparse_16_probe` for X-17 and `fixed_pixel_geometry` for X-30. X-21 parity is free of `2.116`; the timing row records **2.116009 s**, `single_run_no_comparator`, and `point_delta=null`. The quoted `C-002 confirmed` CLI search returned **0 active / 1 historical** hit. Policy v1 records `gpu_qualification="open"`. Withdrawing any one of `I-ASSR`, `S-R05`, or `V-X33-README` collapsed `F-186`. [Active projections](/home/kmosoti/Projects/labs/violet/knowledge/schema.sql:279)
- **Retrieval.** All **144 ordered result lists** reproduced under the audit’s common query policy, including all 36 `baseline_historical_top10` traces. `F-25` earned X-14 scoped-negative credit at ranks **3 and 2**. `AN-X14-RETRIEVAL` still earns *general sufficiency* credit. `F-86` alone earned X-06 credit, at rank **5** on one query. The ordinary-behavior analysis earned zero equal-deadline credit despite ranking second twice. [Frozen judgments](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/intents.rs:73) · [Audit results](/home/kmosoti/Projects/labs/violet/experiments/X-40/kb-ablation-audit.md)
- **Relational and hypergraph checks.** All four named tables are `WITHOUT ROWID`. The `AFTER INSERT`, `BEFORE UPDATE`, and `BEFORE DELETE` triggers are present. The cycle-restoring delete, update, conflict-replacement, and deferred-FK fixtures were rejected, as were LF, CR, and NUL in the tested IDs. At **4,200 levels**, independent SQL replay matched all **4,204 expected collapsed IDs**, including the terminal edge, and rollback restored the starting set. SQL agreed with an independent topological evaluator on **125/125** single-premise cuts. The X-30 shared-root cut collapsed the target, and all **21** study, shard, and epoch cuts preserved lineage. [Schema guards](/home/kmosoti/Projects/labs/violet/knowledge/schema.sql:410) · [Counterfactual checks](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_e.rs:73)
- **Historical evidence and execution.** All **83 attempt rows** and **1,298 metric cells** matched the baseline in every column. The six historical shards were byte-identical to the baseline commit. Historical pin gaps remain **19 Git / 5 input / 7 evaluator**. `python3 -B knowledge/build.py --check` passed, and `/data/cargo-target/debug/xtask kb-audit --check` reproduced both reports byte for byte. The original X-33 KB assertions **01–06** passed with database and file effects redirected to memory. Disk-backed storage cases **07–09** were outside that replay. [X-33 cases](/home/kmosoti/Projects/labs/violet/experiments/X-33/test_kb_and_storage.py:99)

### Verified identities

| Artifact | SHA-256 or Git commit ID |
|---|---|
| `study/leonardo-v0` | `abb9f2c00d4afaba49c99324fd2184939cf3619f` |
| `baseline_db_sha256` | `ca771511290500233d943727f5a36b50251c549417615ac00403b34824733d76` |
| Curated `knowledge/violet.sqlite3` | `30be891d5276f48c86053b4a2770384336fbdc993fcbceb7f7cc04b505cd1bd2` |
| `inputs_sha256` · 445 path/digest pairs | `081d9dc5cd886bc8a98da804bc69a77e1d4be937ac80bd5f91e2c19641c119eb` |
| `code_sha256` · 14 files | `c0f70ec23581d64c3807a1326027841b260afb446845df92f0e50ea96cad7d25` |
| `judgments_sha256` · 12 intent specifications | `3bdaacdc32bdb23961af73f9d8b36ac642d6a582ddb61a0ab42b21e5893e44f6` |
| Deployed Atlas | `d61d4396e4dd2749dc5c8646748b770c9ba984540bdf31ed9763a91706be91a2` |

**Custody attestation.** This review accessed zero `prompts_confirm.json` files and zero per-item `confirm` split or prompt prose in the checkout or `/data/violet`. Experimental mutations and rendered test output were confined to memory. No repository file, deployed artifact, bookmark, or study state was modified.

### Sol Round 4 Resolution Summary

1. **Retained prior audit output:** Preserved the Round 3/4 receipt at [`kb-ablation-audit-r3-failed.md`](/home/kmosoti/Projects/labs/violet/experiments/X-40/runs/kb-ablation-audit-r3-failed.md) and `.json`, registered in [`ledger.json`](/home/kmosoti/Projects/labs/violet/workflow/ledger.json).
2. **Closed `NULL` and non-text primary-key identities:** Added explicit `NOT NULL` and `typeof(...) = 'text'` (plus `length(trim(...)) > 0`) guards across Epoch-1 PK/composite-PK columns and explicit `NOT NULL` across Epoch-2/3 `STRICT` primary keys in [`schema.sql`](/home/kmosoti/Projects/labs/violet/knowledge/schema.sql), verified directly by `sql_null_id_rejected` in [`exp_f.rs`](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_f.rs).
3. **Repaired legacy CLI Atlas direct-write consumer parity:** Switched [`workflow/kb`](/home/kmosoti/Projects/labs/violet/workflow/kb) `cmd_atlas` from `JOIN search` to `LEFT JOIN search` with the same `COALESCE(...)` fallback as pure-Rust [`kb_data.rs`](/home/kmosoti/Projects/labs/violet/xtask/src/atlas/kb_data.rs), added `--output -` streaming, and extended [`exp_ab.rs`](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_ab.rs) & [`exp_f.rs`](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_f.rs) to assert exact ID-set equality across SQL, Rust `load_kb_from_conn`, and CLI `workflow/kb atlas` HTML JSON on both live and direct-write fixtures (disk and read-only `:memory:`).
4. **Refined Experiment B sentinel & navigation verification:** Filtered `q_succ` to withdrawing lineage relations (`supersedes`, `invalidates`, `falsifies`) with withdrawing dispositions (`superseded`, `falsified`, `invalidated_methodology`, `retracted`), asserted `scoped_only_in_successor_nav == 0`, and verified exact record kinds, withdrawal dispositions, successor IDs, and non-exact `ID:kind` mention lists across 6 sentinels (`F-168`, `F-169`, `F-173`, `C-002`, `C-006`, `V-D-WEIGHTS-READOUT`).
5. **Separated Experiment D controlled body-overlay attribution & completed Stage 8 + provenance gates:** Split `exp_abd.rs` into [`exp_ab.rs`](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_ab.rs) and [`exp_d.rs`](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_d.rs) (`<= 350` LOC/file), added `controlled_body_cells` holding all `1,032` curated docs & `880` active IDs fixed (`21/36 = 0.5833 -> 24/36 = 0.6667`, `0` obsolete in both arms) alongside active-set diff metrics (`763` shared, `132` removed, `117` added, `36` changed bodies), replaced aliased Stage 8 with `compute_kb_closure` on the curated `1,032`-record graph with raw `historical_search` bodies vs Stage 9 effective overlays, gated `diamond_and_shared_root_cuts_ok` + `sql_null_ids_rejected` inside `AuditGates::all_passed`, embedded `baseline_git_commit`, `source_git_commit`, and `curated_db_logical_sha256` inside `AuditReport`, and verified the external `AuditProvenanceEnvelope` (`kb-ablation-audit.provenance.json`, binding raw disk `curated_db_file_sha256`, `curated_db_bytes`, and report SHA-256s) in `xtask kb-audit --check`.

---

## Round 5 — Independent Verification & Three-Gap Audit

- **Reviewer Model:** `gpt-6.2-astra` (`model_reasoning_effort="xhigh"`, `sandbox=read-only`)
- **Codex Session:** `01a21463-3a10-7cd2-a057-f3068361f421`
- **Custody Attestation:** Zero `prompts_confirm.json` or per-item `confirm` prose accessed.

**Round 5 PI verdict — REVISIONS REQUIRED. Keep X-41 gated.**

I verified `study/leonardo-v0` at seal commit `ba0d9ace1347f5522cee8b9c2c3657ec9505dfa8`, directly following source commit `2e3ed0142fd16023aa9683ebe9a888ad6271d701`. Both required check commands passed. The retrieval results, deployed Atlas, and provenance hashes reproduced. Three verification gaps remain.

| Finding | Independent evidence | Required correction |
|---|---|---|
| **Successor navigation can return a nonexistent record.** | All 52 expected successors resolve on the sealed database, and both named `scoped_only` sources are excluded. On Experiment F’s own fixture, however, `q_succ('DW-PA')` returned `S`, which has no record. In a separate in-memory test, `C-001` returned both `F-01` and an absent source while the expected-pair score stayed **52/52**. | Join successor sources to `live_records`. Keep the lineage event available as history and test that an absent source cannot become a navigation destination. [Successor query](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_ab.rs:208) · [Direct-write fixture](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_f.rs:44) |
| **Two of six sentinels ignore their mention lists.** | All six stored rows reproduced, including `F-185:finding` for `F-169`. Adding mentions of `F-168` and `F-173` to `F-185` made it rank second in both searches for both IDs. Their predicate still accepts those results because it never examines either list. The sentinel’s own `record_kind` also comes from the baseline snapshot. | Assert that both lists are empty for these two sentinels and read the observed kind from the curated record. [Kind lookup](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_ab.rs:228) · [Sentinel predicates](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_ab.rs:254) |
| **SQLite still accepts whitespace-only identities.** | SQLite 3.51.2 rejected `NULL`, BLOB, and space-only keys in all five named tables. All five accepted a tab-only key. A committed tab-only `records.id` appeared in `live_records` as hex `09`, with integrity `ok` and zero foreign-key violations. The sealed database itself contains zero such record IDs. | Extend the blank-ID check beyond SQLite’s default space-only `trim`, and exercise the whitespace cases across all five tables. The current gate tests BLOB and spaces only on `records`. [Schema](/home/kmosoti/Projects/labs/violet/knowledge/schema.sql:9) · [Identity gate](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_f.rs:155) |

**Verified repairs**

- **Experiment D.** Independent scoring reproduced all 16 factorial cells. Full curation moved default sufficient hits from **15/36 to 24/36** and obsolete hits from **14 to 0**. With all **1,032 documents and 880 eligible IDs fixed**, the body overlays moved default hits from **21/36 to 24/36** and conjunctive hits from **14/36 to 18/36**. Filter placement changed none of those results. All eight controlled cells had zero obsolete hits. [Factorial receipt](/home/kmosoti/Projects/labs/violet/experiments/X-40/kb-ablation-audit.md:43)
- **Atlas.** The deployed Atlas embeds the seal commit. Its **1,032 total / 880 live** record sets exactly matched SQL, with zero duplicates and an empty review queue. Its record bodies and liveness flags also matched the legacy renderer. On Experiment F’s fixture, the legacy renderer included `DW-PA`, `DW-PB`, and `DW-V`, yielding **1,035 / 882** and `DW-V` under `surviving_alternate`. The coverage claim needs narrower wording. `kb brief --json` exposes counts and review items, and the Rust parity check converts its record vector to a set before checking cardinality. Add an explicit Rust duplicate check and describe `brief` parity in terms of the fields it exposes. [Parity checker](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_ab.rs:131) · [Deployed Atlas](/data/violet/atlas/index.html)
- **Stage 8, gates, and provenance.** Restoring all 36 historical bodies in memory preserved the exact **152-ID** collapsed set. Independent SQL cuts reproduced all five diamond rows, including both shared-root collapses. `all_passed` includes all 21 named gates. I reproduced the logical database digest and all supplied file hashes, matched the baseline fixture to the database in the baseline Git commit, and verified the retained Round 3 failed receipts byte-for-byte against their predecessors. [Gate calculation](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/mod.rs:181) · [Provenance envelope](/home/kmosoti/Projects/labs/violet/experiments/X-40/kb-ablation-audit.provenance.json)

`python3 -B knowledge/build.py --check` passed. `/data/cargo-target/debug/xtask kb-audit --check` reproduced both reports and the provenance envelope byte-for-byte. The stock X-33 suite stopped during temporary-directory setup on the read-only filesystem. Its six KB test cases passed with file and database effects redirected to memory. Storage cases 07–09 remain unverified at this seal. [X-33 suite](/home/kmosoti/Projects/labs/violet/experiments/X-33/test_kb_and_storage.py:82)

All review mutations were confined to memory. The checkout, on-disk databases, and `/data/violet` remained read-only. I accessed zero `prompts_confirm.json` files and zero per-item confirm prose.

### Sol Round 5 Resolution Summary

1. **Retained prior audit output:** Preserved the Round 5 receipt at [`kb-ablation-audit-r4-failed.md`](/home/kmosoti/Projects/labs/violet/experiments/X-40/runs/kb-ablation-audit-r4-failed.md) and `.json`, registered in [`ledger.json`](/home/kmosoti/Projects/labs/violet/workflow/ledger.json).
2. **Closed nonexistent successor navigation sources:** Joined `SUCCESSOR_NAV_SQL` (`q_succ`) to `live_records` (`JOIN live_records lr ON lr.id = el.source_id`) in [`exp_ab.rs`](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_ab.rs), keeping historical `epistemic_lineage` events intact while excluding absent/unregistered/collapsed sources from navigation destinations; added explicit absent-source regression checks on both `DW-PA` (`S`) and `C-001` (`R5-ABSENT`) via `absent_successor_source_excluded` in [`exp_f.rs`](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_f.rs).
3. **Hardened `F-168` / `F-173` sentinel assertions & curated kind lookup:** Updated `run_experiment_b` in [`exp_ab.rs`](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_ab.rs) to resolve `record_kind` from curated `records` (`cur_kinds`) and require `h_m.is_empty() && a_m.is_empty()` for `F-168` and `F-173`.
4. **Closed all whitespace-only and control-character identities in SQLite:** Replaced space-only `length(trim(...)) > 0` across Epoch-1 and Epoch-2/3 identifier columns in [`schema.sql`](/home/kmosoti/Projects/labs/violet/knowledge/schema.sql) with `GLOB '*[!-~]*' AND NOT (... GLOB '*[' || char(1) || '-' || char(31) || char(127) || ']*') AND instr(..., char(0)) = 0` (plus `typeof(...) = 'text'` on Epoch-1 non-`STRICT` identifiers), and verified rejection of `NULL`, BLOB (`X'0102'`), spaces (`'   '`), tab (`char(9)`), and NBSP (`char(160)`) across all 5 tables (`records`, `nodes`, `analyses`, `epistemic_lineage`, `attempts`) in [`exp_f.rs`](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_f.rs).
5. **Explicit Rust Atlas duplicate check & narrower `brief` parity wording:** Added explicit vector-vs-set cardinality checks (`atlas.records.len() == at_all.len()` and `atlas.needs_review.len() == at_rev.len()`) in [`exp_ab.rs`](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_ab.rs) and narrowed reporting wording to distinguish `kb atlas` duplicate-free ID-set parity from `kb brief --json` counts and `needs_review` parity in [`render.rs`](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/render.rs).

---

## Round 6 — Independent Verification & Single-Schema-Gap Audit

- **Reviewer Model:** `gpt-6.2-astra` (`model_reasoning_effort="xhigh"`, `sandbox=read-only`)
- **Codex Session:** `01a21471-c8b7-7dc2-aebd-b03b66de55ce`
- **Custody Attestation:** Zero `prompts_confirm.json` or per-item `confirm` prose accessed.

**Round 6 PI verdict — REVISIONS REQUIRED. Keep X-41 gated.**

I verified `study/leonardo-v0` at `b41ca8d6c7292e801859131e02891d5d159a9805`, directly following source commit `949573186c3962786520c2015cf3baf523ad6748`. Both requested check commands passed. All 21 audit gates passed, both reports and the provenance envelope reproduced byte-for-byte, and the independent logical database digest and all supplied file hashes matched. [Sealed provenance](/home/kmosoti/Projects/labs/violet/experiments/X-40/kb-ablation-audit.provenance.json)

**One schema correction remains.** With foreign keys enabled, stock SQLite 3.51.2 committed both of these writes on an in-memory copy of the sealed database.

| Field | Observed result |
|---|---|
| `superseded_support_groups.replacement_group_id` | A tab-only replacement (`09` in hex) committed. The original support group disappeared from `effective_support_groups`, its explicitly derived record collapsed, and the recorded replacement resolved to zero groups. The builder already requires a named replacement to exist. [Schema](/home/kmosoti/Projects/labs/violet/knowledge/schema.sql:417) · [Builder rule](/home/kmosoti/Projects/labs/violet/knowledge/build.py:275) |
| `analyses.cohort_id` and `analyses.budget_id` | `AN-X00-GPU-ENFORCE` accepted a tab-only cohort and a budget containing DEL. `effective_analyses` returned the stored values as hex `09` and `417F42`. [Analysis schema](/home/kmosoti/Projects/labs/violet/knowledge/schema.sql:297) |

After commit, `PRAGMA integrity_check` returned `ok` and `foreign_key_check` returned zero rows. The sealed data contains zero violations in these three fields. Apply the identifier checks to all three, preserve `NULL` for an intentionally absent replacement, and add direct-write regressions. The seven columns already covered by Experiment F rejected **287/287** independent invalid inputs and accepted all seven valid controls. [Direct-write gate](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_f.rs:158)

**The other Round 5 corrections passed.**

- All **52/52** frozen successor pairs resolved. With absent and collapsed sources injected, `DW-PA` returned `[]`, `C-001` returned only `F-01`, and all three injected lineage events remained in history. [Successor query](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_ab.rs:124)
- All six sentinels reproduced. `F-168` and `F-173` were live curated `finding` records with empty mention lists. Injecting mentions into `F-185` put it at rank 2 in both searches for both IDs, violating the corrected predicate as intended. [Sentinel checks](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_ab.rs:271)
- The deployed Atlas embedded the seal commit and matched SQL on **1,032 total records, 880 live, zero duplicates, and zero review items**. Its per-ID bodies and status flags matched the legacy Atlas. `kb brief --json` matched the counts and review items it exposes. [Rust cardinality check](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_ab.rs:139) · [Deployed Atlas](/data/violet/atlas/index.html)

**X-33 verification remains partial at this seal.** All five Lean 4.24.0 theorem checks passed with only the permitted axioms. All six KB test cases passed with file and database effects redirected to memory. The unmodified nine-case suite stopped during setup because the sandbox had no writable temporary directory. Storage cases 07–09 therefore remain unverified at this seal. Closing the frozen Experiment F gate requires an unmodified suite run with isolated writable scratch. [X-33 suite](/home/kmosoti/Projects/labs/violet/experiments/X-33/test_kb_and_storage.py:82) · [Frozen acceptance criterion](/home/kmosoti/Projects/labs/violet/experiments/X-40/astra-kb-colloquium.md:154)

The checkout, on-disk databases, and `/data/violet` remained read-only. I accessed zero `prompts_confirm.json` files and zero per-item confirm prose.

### Sol Round 6 Resolution Summary

1. **Retained prior audit output:** Preserved the Round 6 receipt at [`kb-ablation-audit-r5-failed.md`](/home/kmosoti/Projects/labs/violet/experiments/X-40/runs/kb-ablation-audit-r5-failed.md) and `.json`, registered in [`ledger.json`](/home/kmosoti/Projects/labs/violet/workflow/ledger.json).
2. **Hardened remaining Epoch-2/3 identifier & attribution columns:** Added `REFERENCES support_groups(group_id)` plus non-self/non-blank/non-control `CHECK` (preserving `NULL`) on `superseded_support_groups.replacement_group_id`, plus uniform printable-graphic & zero-C0/DEL `CHECK` constraints across `analyses` (`study`, `challenger_arm`, `control_arm`, `cohort_id`, `cluster_unit`, `budget_id`, nullable `multiplicity_family`), `attempts` (`study`, `host_profile`, `policy_revision`, `git_sha`, `input_sha256`, `evaluator_sha256`, `receipt_path`, nullable `fabric_row`), `epistemic_lineage` (`as_of`, `actor`, `source_kind`, `target_kind`, nullable `evidence_path`), `curated_derived_records` (`shard_origin`), `superseded_support_groups` (`shard_origin`), `record_overlays` (`effective_control_arm`, `as_of`, `shard_origin`), and `storage_bundles` (`logical_path`, `tier`, `custody_class`, `status`, nullable digests/URIs/timestamps) in [`schema.sql`](/home/kmosoti/Projects/labs/violet/knowledge/schema.sql).
3. **Added direct-write regression coverage:** Extended [`exp_f.rs`](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_f.rs) to verify `DEL` (`0x7F`) alongside `NULL`, `BLOB`, spaces, tab (`0x09`), and NBSP (`0xA0`) across 11 `NOT NULL` slots including `analyses.{cohort_id,budget_id,challenger_arm,control_arm}`, plus `superseded_support_groups.replacement_group_id` `NULL` acceptance, valid-replacement acceptance, self-replacement rejection, nonexistent-FK rejection, and blank/control rejection.
4. **Isolated writable scratch for Round 7 unmodified X-33 replay:** Provisioned `/tmp/astra_r7_scratch` as the sole writable root for Round 7 while keeping `/home/kmosoti/Projects/labs/violet` and `/data/violet` read-only so `test_kb_and_storage.py` cases `01–09` all execute end-to-end.

---

## Round 7 — Independent Verification & Out-of-Checkout CWD Reproducibility Audit

- **Reviewer Model:** `gpt-6.2-astra` (`model_reasoning_effort="xhigh"`, `sandbox=workspace-write` scoped to `/tmp/astra_r7_scratch` with protected roots read-only)
- **Codex Session:** `01a2147d-b78a-7552-a3f1-a74294c03d3e`
- **Audited Seal Commit:** `3262a368d83831eebbf4ea8772906d547f41b2ee` (`C_source = 4e2f9add46a0d3cb061067c65822a138af690592`)
- **Custody Attestation:** Zero `prompts_confirm.json` or per-item `confirm` prose accessed.

**Round 7 PI verdict — REVISIONS REQUIRED. Keep Study X-41 gated.** Both Round 6 findings are closed at `3262a368d83831eebbf4ea8772906d547f41b2ee`. One reproducibility defect remains in the explicitly requested audit run from scratch.

| `kb-audit --check` working directory | `TMPDIR` | Observed result |
|---|---|---|
| Violet repository root | `/nonexistent/ro` | Exit 0. All 21 gates passed. Both reports and the provenance envelope reproduced byte-for-byte. |
| Violet repository root | `/tmp/astra_r7_scratch` | Exit 0. Same result. |
| `/tmp/astra_r7_scratch` | `/tmp/astra_r7_scratch` | Exit 1 at `run kb brief` with `No such file or directory (os error 2)`. |

The audit hashes the repository’s `workflow/kb` for provenance, then launches `./workflow/kb` relative to the caller’s working directory for both `brief` and `atlas`. The last two runs held the binary and `TMPDIR` fixed. Changing only the working directory caused the failure. Resolve both subprocesses against the same repository root used for hashing, add a regression that invokes the binary from outside the checkout, and reseal after all three runs pass. [CLI launches](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_ab.rs:149) · [Provenance inputs](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/provenance.rs:56)

**Independent checks that passed**

- **Schema.** On an in-memory copy of the sealed database with foreign keys enabled, stock SQLite 3.51.2 rejected **1,429 invalid writes across all 36 hardened fields** and accepted all 47 positive controls. A `NULL` replacement and an existing replacement both committed. Self-replacement failed `CHECK`. A missing replacement failed the foreign key, including at `COMMIT` under deferred enforcement. Integrity and foreign-key checks were clean. [Sealed schema](/home/kmosoti/Projects/labs/violet/knowledge/schema.sql:475)
- **X-33.** The unmodified suite passed **9/9 in 4.825 seconds** using `/tmp/astra_r7_scratch`. Cases 07–09 exercised hardlink accounting, the real local `rclone` offload–evict–hydrate cycle, corruption and drift guards, and fail-closed credential and custody behavior. All five Lean 4.24.0 theorem checks passed with permitted axioms, and both negative controls were rejected. [X-33 suite](/home/kmosoti/Projects/labs/violet/experiments/X-33/test_kb_and_storage.py) · [Lean auditor](/home/kmosoti/Projects/labs/violet/experiments/X-33/formal/audit_axioms.py)
- **Seal and provenance.** `study/leonardo-v0` and the checked-out HEAD both resolved to the stated seal, directly following `4e2f9add46a0d3cb061067c65822a138af690592`. The baseline database matched its Git object. `knowledge/build.py --check` passed. I independently reproduced the database, receipt, input, code, and judgment digests and verified all ten retained failed-receipt files against the seal and ledger. [Provenance envelope](/home/kmosoti/Projects/labs/violet/experiments/X-40/kb-ablation-audit.provenance.json)
- **Deployed Atlas.** Its SHA-256 and embedded seal commit matched. The payload contained **1,032 unique records, 880 live, and zero review items**. Membership and status flags agreed with SQL, and every record body agreed with the CLI Atlas. [Deployed Atlas](/data/violet/atlas/index.html)

Both protected roots remained read-only throughout the review. I accessed zero `prompts_confirm.json` files and zero per-item confirm prose.

### Sol Round 7 Resolution Summary

1. **Retained prior audit output:** Preserved the Round 7 receipt at [`kb-ablation-audit-r6-failed.md`](/home/kmosoti/Projects/labs/violet/experiments/X-40/runs/kb-ablation-audit-r6-failed.md) and `.json`, registered in [`ledger.json`](/home/kmosoti/Projects/labs/violet/workflow/ledger.json).
2. **Anchored `workflow/kb` CLI subprocesses to repository root:** Updated `run_experiment_a`, `check_cli_atlas_sql_parity` in [`exp_ab.rs`](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_ab.rs), `mod.rs`, and `exp_f.rs` so both `brief --json` and `atlas --output -` invoke `root.join("workflow/kb")` with explicit `--root` and `--db` flags rather than relying on `./workflow/kb` relative to the caller's working directory.
3. **Added out-of-checkout binary regression test:** Added [`kb_audit_cwd.rs`](/home/kmosoti/Projects/labs/violet/xtask/tests/kb_audit_cwd.rs) (hashed into `code_sha256` via [`provenance.rs`](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/provenance.rs)) invoking the compiled `xtask` binary from an external temporary working directory (`!outside_dir.starts_with(root)`) and verifying `--check` working-directory/`TMPDIR` invariance across repo-root and external scratch directories.

---

## Round 8 — Final Independent Verification & Principal Investigator Conclusion

- **Reviewer Model:** `gpt-6.2-astra` (`model_reasoning_effort="xhigh"`, `sandbox=workspace-write` scoped to `/tmp/astra_r8_scratch` with protected roots read-only)
- **Codex Session:** `01a21490-a6bf-7002-bec0-676bf99aa211`
- **Audited Seal Commit:** `ebe2849684af2fa7642a9e700093b11124579f80` (`C_source = 5629e39df31466763fa5024c1f18b67bfcecb89c`)
- **Custody Attestation:** Zero `prompts_confirm.json` or per-item `confirm` prose accessed, on disk or in Git history.

**Round 8 final PI verdict — SIGNED OFF.** Study X-40’s KB epistemic ablation, schema truth-maintenance, and out-of-checkout CLI reproducibility pass at seal `ebe2849684af2fa7642a9e700093b11124579f80`. Both `HEAD` and `study/leonardo-v0` resolved to that commit. Its direct parent is the audited source `5629e39df31466763fa5024c1f18b67bfcecb89c`. Sol may record this verdict, promote `AN-X40-KB-EPISTEMIC-ABLATION`, reseal, and then launch Study X-41 on the documented single-worker queue.

### Round 7 finding

**H2 is confirmed.** The prior runner launched `./workflow/kb` relative to the caller’s working directory. It already passed `--db`. The fix anchors both `brief` and `atlas` to the same repository root used for provenance and passes `--root` and `--db` explicitly. I also invoked both CLI commands directly from external scratch and verified their output against SQLite. [CLI launch sites](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_ab.rs:149)

I ran `/data/cargo-target/debug/xtask kb-audit --check` once per cell, serially. Every run passed all **21 gates** and reproduced the Markdown, JSON, and provenance envelope byte-for-byte.

| Working directory | `TMPDIR=/tmp/astra_r8_scratch` | `TMPDIR=/nonexistent/ro` |
|---|---|---|
| Violet checkout | Exit 0 | Exit 0 |
| `/tmp/astra_r8_scratch` | Exit 0 | Exit 0 |

The compiled `kb_audit_binary_succeeds_from_outside_checkout` regression passed **1/1**. It generated fresh output from an external directory and exercised sealed `--check`. Its source is included in the verified code digest. [Regression test](/home/kmosoti/Projects/labs/violet/xtask/tests/kb_audit_cwd.rs:40)

**Concurrency qualification.** Two simultaneous audits in separate PID namespaces both received PID 2 and selected the same writable `violet_kb_audit_dw_2.sqlite3`. Both exited 1, one with `no such table: files` and the other with `disk I/O error`. Parallel controls with distinct fixture filenames both passed. This is a reproducible limitation for concurrent runners sharing scratch. The project’s single-worker queue excludes that overlap, so it does not block X-41. [Experiment F temporary database](/home/kmosoti/Projects/labs/violet/xtask/src/kb_audit/exp_f.rs:203) · [Worker execution policy](/home/kmosoti/Projects/labs/violet/workflow/README.md:54)

### Epistemic and schema evidence

- On the **36 frozen queries**, active sufficient recall@5 rose from **0.4167 to 0.6667**, obsolete top-five hits fell from **14 to 0**, and **10/10** negative-control intents returned a scoped witness. Historical exact-ID retrieval ranked **914/914** originals first. Active retrieval ranked **763/763** live originals first, with zero withdrawn originals returned. [Ablation receipt](/home/kmosoti/Projects/labs/violet/experiments/X-40/kb-ablation-audit.md)
- On an in-memory copy of the seal, an independent topological evaluator and stock SQLite **3.51.2** returned identical collapsed-ID sets at baseline and after four X-32 interventions. `AN-X32-VIDEO-TRANSFER` survived withdrawal of `F-169`, `F-173`, and both together. It collapsed on withdrawal of `V-X32-RESULTS`. Rollback restored the original 152 collapsed IDs. SQLite accepted null and valid replacement groups and rejected self-replacement, blank and control-bearing IDs, and missing replacements, including at deferred commit. Integrity and foreign-key checks were clean. [Sealed schema](/home/kmosoti/Projects/labs/violet/knowledge/schema.sql:473)
- `knowledge/build.py --check` passed. The unmodified X-33 cases **01–09 passed 9/9** with writable scratch. All **457** indexed file digests matched their seal-commit blobs. All six prior receipt pairs were present in the ledger, and the newest pair matched the previous seal byte-for-byte. [X-33 tests](/home/kmosoti/Projects/labs/violet/experiments/X-33/test_kb_and_storage.py) · [Retained receipts](/home/kmosoti/Projects/labs/violet/workflow/ledger.json:969)

### Verified seal

| Artifact | Independently observed SHA-256 |
|---|---|
| SQLite file · 6,041,600 bytes | `2a69a6c88595fb2d77f47814ec99982784b8686a68cde2bff596fef9612e7cda` |
| SQLite logical content | `8299a93cc542302cce1e13f94eb6d30dc15efcda4d860c2cf15d19fcae661c64` |
| Audit Markdown | `512ffe8273df7320d2668e8aead4406933bd3ded78ef375f56277bb726e39836` |
| Audit JSON | `31915fc928a7f49f361edaef342ccc91325c442e9868027f287ed557fb515187` |
| Provenance envelope | `a7865a15fdcf0de2384949fb029da58387fc93ab32392749a186593056540e24` |
| Deployed Atlas · 4,014,658 bytes | `d896f191d9371651e6b8d55441afeeb515425c5690162838bc0175d8392f4f82` |

The Atlas embedded the exact seal commit. All **1,032** record IDs, bodies, and status flags agreed with SQL and the CLI Atlas, including **880 live**, **152 collapsed**, and **zero** review items. I independently reproduced the input, code, and judgment digests in the envelope. [Deployed Atlas](/data/violet/atlas/index.html) · [Provenance envelope](/home/kmosoti/Projects/labs/violet/experiments/X-40/kb-ablation-audit.provenance.json)

Both protected roots remained read-only. All review writes were confined to `/tmp/astra_r8_scratch`. I accessed zero `prompts_confirm.json` files and zero per-item confirm prose, on disk or in Git history.

### Sol Post-Sign-Off Closure

- Recorded Round 8 `SIGNED OFF` verdict verbatim above, promoted `AN-X40-KB-EPISTEMIC-ABLATION` (`canonical_status: "tested"`, `disposition: "promoted"`) in [`wave5_kb_curation.json`](/home/kmosoti/Projects/labs/violet/knowledge/records/wave5_kb_curation.json), updated [`manifest.json`](/home/kmosoti/Projects/labs/violet/knowledge/records/manifest.json) and [`ledger.json`](/home/kmosoti/Projects/labs/violet/workflow/ledger.json), and executed the final deterministic reseal onto `study/leonardo-v0` ahead of Study `X-41`.
- Noted Astra's concurrency qualification (`violet_kb_audit_dw_{pid}.sqlite3` collision across simultaneous separate PID namespaces sharing scratch, excluded on Violet's single-worker queue).
