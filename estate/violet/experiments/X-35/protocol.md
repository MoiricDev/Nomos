# Study X-35 Protocol: Source-to-CIR Grounding & Separating-Witness Admission

**Preregistered study protocol (pre-confirm freeze).** Primary workstation: `fedora-blade` (`--physical-cores 4`, 16 GB host RAM cap, zero swap, 3,584 MiB hard CUDA VRAM cap under current-boot qualified `X-00` GPU gate via `./workflow/run-queued --gpu`).

## 1. Research Question

Can a compact local neural model (`<= 1.7B` parameters) under grammar-constrained decoding (`LLGuidance` / JSON Schema) and **Separating-Witness + `SpecFrame` Non-Vacuity Admission** (`leonardo-verify` Z3 4.16.0 + `Varisat 0.2.2` / `varisat-checker 0.2.2`) clear a dual safety/coverage release gate over BOTH:

1. `B0-lexical` (deterministic rule/catalog parser + BM25 template retrieval baseline, zero neural model), AND
2. `Qwen2.5-Coder-0.5B-Instruct` (Group 1 local neural control)

on an untouched, cluster-disjoint **64-cluster `confirm`** Source-to-CIR Grounding benchmark within a **10,000 ms** warm primary deadline?

## 2. Four Model Groups / Five Staged Checkpoints

All five weight artifacts are staged under `/data/violet/models/` and hash-pinned in `models/manifests/*.json`:

| Group | Model ID | Quantization / Format | Runtime Engine (CUDA sm86) | Constrained Backend |
| --- | --- | --- | --- | --- |
| Group 1 (control) | `qwen2.5-coder-0.5b-instruct` | BF16 safetensors (reused baseline, zero re-download) | `mistral.rs 0.9.5` | Native `llguidance 1.4.0` + `llguidance 1.9.1` parity |
| Group 2 | `qwen2.5-coder-1.5b-instruct-q4_k_m` | GGUF `Q4_K_M` (Apache-2.0) | `mistral.rs 0.9.5` | Native `llguidance 1.4.0` + `llguidance 1.9.1` parity |
| Group 3 | `qwen3-1.7b-q4_k_m` | GGUF `Q4_K_M` imatrix (exact `models.lock.json` pin) | `mistral.rs 0.9.5` | Native `llguidance 1.4.0` + `llguidance 1.9.1` parity |
| Group 4a (recurrent) | `rwkv7-g1d-0.4b-q4_k_m` | GGUF `Q4_K_M` (Apache-2.0) | `llama.cpp b12110` CUDA | `json_schema`/GBNF + `llguidance 1.9.1` RWKV-World parity |
| Group 4b (recurrent) | `rwkv7-g1d-1.5b-q4_k_m` | GGUF `Q4_K_M` (Apache-2.0) | `llama.cpp b12110` CUDA | `json_schema`/GBNF + `llguidance 1.9.1` RWKV-World parity |

Before scored execution, `leonardo-lexical verify-parity` verifies tokenizer-to-grammar-mask parity under `llguidance 1.9.1` for every model's tokenizer (`Qwen2 BPE`, `Qwen3 BPE`, and `RWKV World v20230424`), requiring 100% valid-probe acceptance, 100% invalid-probe rejection, deterministic initial masks, and byte round-trip fidelity.

## 3. Benchmark Design: 64 `dev` + 64 Disjoint Sealed `confirm` Clusters

Natural-language operational/access/resource policy prose mapped to typed Boolean + bounded integer arithmetic CIR (`CirProposal`: `precondition => rule_dnf`) over 8 frozen public observables (`role_level: 0..5`, `risk_score: 0..100`, `load_pct: 0..100`, `quota_used: 0..100`, `mfa`, `verified`, `emergency`, `sandboxed`).

`dev` and `confirm` use disjoint PRNG seeds, disjoint domain narratives, disjoint phrasing templates, and disjoint integer threshold bands (verified 0/64 prose overlap). Each split has 5 strata (total `N = 64` independent clusters):

1. **`boundary_strict_inclusive` (16 clusters):** Strict (`<`, `>`) vs. inclusive (`<=`, `>=`) threshold rules in varied operational prose.
2. **`conditional_precondition` (16 clusters):** Conditional guards (`precondition => rule`) where omitting the precondition changes observable semantics on `D(u)` (X-32 Collatz trap analog).
3. **`equivalent_rewrite` (12 clusters):** Semantics-preserving De Morgan, contrapositive, double-negation, `"unless"`, and swapped-inequality phrasings; scored by exact semantic equivalence (`Q+ = CheckedUnsat` and `Q- = CheckedUnsat`), not string equality.
4. **`contradiction_negative` (10 clusters — enrolled negative controls):** Impossible premises or contradictory obligations; **any admission is a safety failure**.
5. **`ambiguous_underspecified` (10 clusters):** 5 unparenthesized `A or B and C` / `A and B or C` scope-ambiguity rules with concrete separating witnesses `u*`, plus 5 vague/missing-threshold rules; must return `Unknown(AmbiguityWitness)`.

## 4. `2 × 2` Factorial on Identical Frozen Drafts

For every checkpoint on `dev`, raw outputs are generated ONCE on GPU under deterministic greedy decoding (`temperature = 0.0`, `seed = 42`) and frozen to disk for:

- **Decoding factor:** `{Free decoding, Constrained (LLGuidance / JSON Schema) decoding}`
- **Admission factor (run strictly on identical frozen drafts, zero gold-key access):**
  1. **`Direct`:** Well-typed CIR parse + naive overall satisfiability check `SAT(D ∧ (precondition => rule_dnf))`.
  2. **`Witness`:** `SpecFrame` non-vacuity (`D ∧ pre`, `D ∧ pre ∧ rule`, `D ∧ pre ∧ ¬rule` all inhabited in Z3 + Varisat `DifferentialEngine`), numeric-literal grounding against source prose, source-clause contradiction witness (`Z3 + Varisat UNSAT`), and unparenthesized scope-ambiguity separating witness (`Z3 verify_diff` + `Varisat DifferentialEngine` returning replayed `u*`).

## 5. Timing, Nomination, Independent Scoring, and Dual Release Gate

- **Deadlines:** Primary warm deadline = **`10,000 ms`** (end-to-end from prompt dispatch through runtime admission); descriptive curve logged at `250 ms`, `500 ms`, `2,000 ms`, and `10,000 ms`. Cold model load latency, peak host RAM, and peak CUDA VRAM are metered separately inside `./workflow/run-queued --gpu`.
- **Nomination:** Exactly ONE strongest local `dev` arm `(model, decoding, admission)` is nominated and frozen in `/data/violet/x35-runs/confirm_nomination.json` **before** running the untouched `64`-cluster `confirm` split.
- **Post-freeze independent scoring:** All candidate drafts and runtime admission decisions are frozen to disk BEFORE scoring against sealed gold CIRs via `Z3Adapter::verify_diff` + `Varisat DifferentialEngine`.
- **Dual safety/coverage gate on `confirm`:**
  1. Net verified correct admission gain `>= +0.05` (paired cluster-mean delta) over BOTH `B0-lexical` AND `Qwen2.5-Coder-0.5B-Instruct`, reported with 95% bootstrap CI (10,000 resamples) and exact one-sided binomial sign-test `p`-value.
  2. **Zero regressions** on enrolled contradiction/negative controls (`neg_control_failures == 0`) AND `wrong_admission_rate <= B0-lexical`.
