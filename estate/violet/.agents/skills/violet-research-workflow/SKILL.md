---
name: violet-research-workflow
description: >-
  Operational runbook for Violet studies: parallel JJ swarm execution without workspace
  collisions, 0-CU pre-flight scientific and schema gates, Astra/Carbon/Hydrogen colloquium
  escalation, and SQLite KB plus pure-Rust Atlas sealing. Use when designing, implementing,
  executing, or sealing a Violet experiment or multi-agent research wave.
---

# Violet Research & Experimental Workflow Runbook

## 1. Parallel Swarm Execution on Colocated `JJ_Git`
- **Never use `swarm{workspace:"share"}` on colocated `JJ_Git`** (it fails with `failed to share any workspace`).
- Pre-create one isolated Jujutsu workspace per concurrent author from the clean study parent commit:
  `jj workspace add /data/violet/ws-<role>`
- Spawn authors with `workspace:"inherit"`, strictly disjoint file lists, and frozen shared JSON/filename contracts; spawn one read-only `verifier` worker to audit contract parity, `<= 350` LOC/file, `#![forbid(unsafe_code)]`, and zero path collisions before landing.
- Keep at most one active `monitor` across waves and keep board posts terse to conserve quota.
- Apply global `~/.agents/skills/jj-swarm-ops` hygiene for long tasks and shutdown (shared across `agy`, `claude`, and `codex`): verify `pgrep` and output mtimes before intervening on `[stall]` alerts, and post a terse `[done]` message with **no `@` mentions** prior to `swarm kill`.
- After `[VERIFIED]`, kill wave workers, linearly rebase commits onto the study bookmark (`jj rebase -r <rev> -d <dest>`), and clean up temporary workspaces (`jj workspace forget <name> && rm -rf /data/violet/ws-<name>`).

## 2. Pre-Flight `0 CU` Scientific & Mechanical Gates
Run these local checks before spending Colab CU or local Blade GPU slots:
1. **`100%` `typed_obs` Sanity Gate:** Verify bitemporal replay, `SurfaceIR -> CoreCIR` lowering, Z3+Varisat parity, durable (`<= 32,768 B`) and visible-read (`<= 4,096 B`) byte bounds, and `overlap_audit == 0` across all train/dev/calib/confirm splits.
2. **Explicit Stratified Quotas (Zero Stride Sampling):** Never subsample multi-family datasets with modulo stride (`idx % k`). Assign explicit balanced per-family counts and assert every family count `> 0` in tests.
3. **Recursion-Free `LLGuidance` Schemas & Clean Prompts:** Keep constrained-decoding JSON schemas strictly recursion-free (`llguidance 1.9.1` and `mistral.rs 0.9.5` / `llguidance 1.4.0`). Prefer clean single-rule prompts with dynamic domain schemas over stuffing verbose symbol-binding tables into `<= 2B` prompts.
4. **Content-Key Alignment:** Join multi-source benchmarks by immutable content/timestamp keys rather than positional array indices.
5. **Pre-Confirm Nomination Lock:** Freeze a calibration-only `*_confirm_nomination.json` artifact before running any `confirm` Blade GPU slot, and verify its presence and SHA-256 inside the Rust slot runner.
6. **Type/Sort Guards, Prompt Symmetry & Direct-Parent Diffing:** Fail closed on out-of-contract sort/operator combinations prior to IR expansion; verify identical prompt envelopes across competing experimental arms; and diff post-training diagnostics against their hash-pinned direct parent checkpoint rather than an un-tuned base model.
7. **External Corpus Custody Gate:** Before exporting derived corpora to external hosting (e.g., private Hugging Face dataset repositories), verify repository privacy (`private == true`) and pass fail-closed cryptographic + n-gram zero-overlap checks against all evaluation, holdout, and calibration splits.
8. **Realistic Qualitative Evaluation:** Never rely solely on micro-loss or tiny synthetic probes to claim conversational or reasoning gains; include representative multi-turn and domain-realistic evaluation prompts alongside deterministic probes.
9. **Failure-Triggered Literature Refresh:** On major training, inference, or protocol failures, research contemporary (`2025–2026+`) peer-reviewed and arXiv publications, record a synthesis note with citations and experiment mappings, and refresh the KB/knowledge vault rather than tuning blindly.

## 3. Colloquium & Escalation Discipline
- Reserve `Astra` (`xhigh`) for genuinely uncertain architectural or statistical rulings; pass exact decision, competing hypotheses, evidence paths, and falsification thresholds.
- Pair `Astra` with `Carbon` adversarial critique and deterministic `Hydrogen` subagents for code/literature verification; never let research assistance bleed into scored offline candidate measurements.

## 4. KB, Ledger & Pure-Rust Atlas Sealing Checklist
1. Record study protocol, receipts, and result markdown under `experiments/X-<N>/`; add the knowledge record JSON under `knowledge/records/` and register it in `knowledge/manifest.json`, `knowledge/review.json`, and `workflow/ledger.json`.
2. In `epistemic_lineage`, use ONLY valid `target_disposition` values: `superseded`, `falsified`, `invalidated_methodology`, `scoped_only`, `retracted`, `waived`.
3. Rebuild and verify in exact order:
   ```bash
   workflow/run-cpu -- python3 -B knowledge/build.py
   workflow/run-cpu -- python3 -B knowledge/build.py --check
   cargo +1.100.1 run --locked --offline -p xtask -- atlas
   cargo +1.100.1 run --locked --offline -p xtask -- verify-boundaries
   cargo +1.100.1 test --offline -p xtask --test kb_audit_cwd
   ```
4. Never overwrite `/data/violet/atlas/index.html` with legacy `workflow/kb atlas`, and never push unless the user asks.
