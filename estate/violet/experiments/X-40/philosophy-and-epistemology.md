# Pillar III: Philosophy & Epistemology of Grounded Neuro-Symbolic Inquiry

---

## 1. Symbol Grounding, Tarskian Truth, and Sellars's "Myth of the Given"

### 1.1 Internal Tarskian Coherence vs. Empirical World-Grounding

- **Harnad (1990, [doi:10.1016/0167-2789(90)90087-6](https://doi.org/10.1016/0167-2789(90)90087-6)) & Mollo & Millière (2023, [`arXiv:2304.01481`](https://arxiv.org/abs/2304.01481)):**
  Harnad posed the **Symbol Grounding Problem**: syntactic manipulation over arbitrary token symbols defines only a circular symbol-to-symbol merry-go-round unless bottom-up iconic/categorical representations anchor elementary symbols to non-symbolic causal reality. Mollo & Millière extend this to the **Vector Grounding Problem** for LLMs: distributional geometry in high-dimensional weight space encodes relational structure across text without automatically establishing *world-involving referential grounding* to physical environments or external verifiers.
- **Tarski's Model-Theoretic Satisfaction (1944, [doi:10.2307/2267887](https://doi.org/10.2307/2267887); [SEP](https://plato.stanford.edu/entries/tarski-truth/)):**
  Tarski's semantic conception defines truth *strictly inside a formal object language relative to a model structure* $\mathcal{M} = (U, I)$: $\mathcal{M} \models \varphi$. In Violet, `Z3` and `Varisat` decide whether $N$ and $O$ agree over `SpecFrame`'s mathematical model $\mathcal{M}_{\text{SpecFrame}}$ ($Q_+ = Q_- = \mathsf{UNSAT}$). **This proves internal coherence relative to a formalization—it proves nothing about whether $\mathcal{M}_{\text{SpecFrame}}$ accurately reflects the world.**
- **Sellars's "Myth of the Given" (1956; [SEP](https://plato.stanford.edu/entries/sellars/)):**
  Wilfrid Sellars distinguished the **logical space of causes** (raw physical stimuli: pixels, audio frames, sensor bytes, neural activations) from the **logical space of reasons** (conceptual claims bearing normative justification, truth-aptness, and inferential commitment). The "Myth of the Given" is the illusion that raw causal episodes directly hand the reasoner infallible, pre-conceptual epistemic facts.

### 1.2 Direct Diagnosis of Violet's `X-29` and `X-32` Empirical Grounding Failures

`[OBSERVED EMPIRICAL]` ([`experiments/X-29/scientific-decision.md`](file:///home/kmosoti/Projects/labs/violet/experiments/X-29/scientific-decision.md), [`experiments/X-32/video/claim-boundary-result.md`](file:///home/kmosoti/Projects/labs/violet/experiments/X-32/video/claim-boundary-result.md)):

1. **`X-29 H1` (`4/16` raw CoGenT & `0/32` native `ConceptARC` vs. `16/16` privileged CoGenT; [`ConceptARC arXiv:2305.07141`](https://arxiv.org/abs/2305.07141)):**
   When supplied with privileged official scene descriptions on CoGenT (already translated into clean object-relation predicates inside the *space of reasons*), Violet's symbolic rule operator solved **`16/16`**, whereas on raw CoGenT images it dropped to **`4/16`**, on separate native visual grids (`ConceptARC`) it scored **`0/32`**, and across native visual tasks enabled vs. disabled scored **`21/64` vs. `24/64`**. The rule engine did not lack deductive competence; rather, treating pre-parsed predicates as an unproblematic "Given" masked the entire perceptual transduction gap (`LoweringBinding`: pixels $\to$ typed predicates). In `X-29 H3`, `LongMemEval` similarly omitted `question_date` and answered **zero grounded queries** (`1/60` overall).
2. **`X-32` Video Transfer (`2/24` local grounded transfers; `2/7` quotation-only semantic support & `trusted_card_match` counterexample):**
   In `X-32`'s claim-boundary audit, only **`2/7`** checks tested actual quotation/semantic support against source transcripts, while holding a synthetic typed claim and trusted card fixed showed the Rust verifier **accepted the claim alongside both an *unrelated* same-time report and a *contradictory* same-time report**, rejecting only a disjoint interval, removed condition, or wrong unit! As `X-32` itself diagnosed: the verifier certified *typed structural correspondence + timestamp proximity* (Tarskian coherence with the trusted card), leaving *whether the perceptual video/speech report actually supported the claim* unverified.

---

## 2. Lakatos, Quine–Duhem, Peirce, Brandom, Pearl & Whitehead

### 2.1 Quine–Duhem Holism & Refutation Credit Assignment Across Three Layers

**Quine (1951, [doi:10.2307/2181906](https://doi.org/10.2307/2181906)) & Duhem ([SEP](https://plato.stanford.edu/entries/scientific-underdetermination/)):**
No single hypothesis confronts empirical reality in isolation; only the conjunction of theory, auxiliary assumptions, and instrumentation faces the tribunal of experience. In `Leonardo v0.2`, every real-world prediction or simulator action depends on the conjunction:
$$\underbrace{\mathrm{LoweringBinding}}_{\text{perception / sensors / tokenization}} \;\land\; \underbrace{\mathrm{CIR}\; (N)}_{\text{candidate rule / policy}} \;\land\; \underbrace{\mathrm{SpecFrame}\; (D)}_{\text{background ontology & domain}} \;\vdash\; \text{Predicted Outcome}.$$
When an observed outcome falsifies the prediction (e.g., `ScienceWorld` `boil` scoring `0/100`, or `X-32` admitting a claim alongside a contradictory report), logic alone underdetermines which of the three layers is at fault. Worse, **double-fault cancellation** can hide genuine bugs: errors in `LoweringBinding` and `SpecFrame` (or `CIR` and reward/timeout scoring) can compensate on aggregate accuracy unless tested separately.

**Protocol for Identifiable Credit Assignment (`[HYPOTHESIS / METHODOLOGY]`):**
Borrowing the experimental clamping logic of [`decision-charter.md`](file:///home/kmosoti/Projects/labs/violet/experiments/reasoning-expedition/decision-charter.md) (`X-29`), strengthen single-pass clamping with **matched source interventions**:
1. **Isolate `LoweringBinding` with Matched World-Grounding vs. Scoped Lexical Checks:** Compare oracle/privileged observables vs. raw sensory extraction while holding `CIR` and `SpecFrame` fixed, AND run matched source-interventions (independently perturbing underlying video/text reports vs. typed cards) to distinguish true world-grounding from scoped lexical compliance (`X-32`).
2. **Isolate `SpecFrame` ($D$):** Run `DiffLattice` non-vacuity ($D \land \text{pre}$, $D \land \text{pre} \land \text{rule}$, $D \land \text{pre} \land \neg\text{rule}$) and check omitted context variables (`question_date` parity in `X-42`, odd-input preconditions, or masked solver timeouts).
3. **Isolate `CIR` ($N$):** With `LoweringBinding` and `SpecFrame` frozen (`Authority.lean`), compute $(Q_+, Q_-)$ across candidate `CIR` hypotheses to pinpoint boundary, guard, or connective errors.

### 2.2 Lakatos (*Proofs and Refutations*) — Three Responses to Refutation

In *Proofs and Refutations* ([Lakatos 1976](https://doi.org/10.1017/CBO9781139171472)), mathematical knowledge advances not monotonically from axioms, but through conjectures, proofs, and counterexamples ("monsters"):

| Lakatosian Strategy | Mathematical / Neuro-Symbolic Behavior | Manifestation in Violet Studies |
| --- | --- | --- |
| **Monster-Barring** | Redefining terms ad hoc to exclude awkward counterexamples without fixing the conjecture. | Over-restricting `SpecFrame.reachable_domain_def` $D(u)$ or rejecting valid OOD phrasings as "out of scope" so metrics stay artificially high (`vacuous domain` trap). |
| **Exception-Barring** | Retreating defensively (`abstain` or special-case patches) whenever an unfamiliar pattern appears, sacrificing generality to avoid refutation. | **`X-37` OOD Over-Abstention (`[OBSERVED EMPIRICAL]`):** `qwen05b-lora-k1` abstained on **`22/44` (`50.0%`)** groundable `confirm` items—achieving `10/10` safety and low wrong admissions (`0.1875`) by refusing to engage unfamiliar linguistic phrasings. |
| **Lemma-Incorporation** | Inspecting the failed proof/rule to identify the hidden *guilty lemma*, incorporating that explicit condition into `precondition` or `SpecFrame` so the conjecture grows in precision and scope. | **`X-32` Collatz odd-input guard & `X-35`/`X-39` `SpecFrame` Non-Vacuity (`[OBSERVED EMPIRICAL]`):** Requiring `D /\ pre /\ rule` and `D /\ pre /\ ~rule` turns silent vacuous implications (`P => P`) into explicit conditional rules (`16/16` `conditional_precondition` on `confirm` in `X-39`). |

### 2.3 Peirce's Abduction–Deduction–Induction Loop, Brandomian Inferentialism, Pearl's CHT, and Whitehead

- **Peirce's Triadic Inquiry ([SEP Peirce](https://plato.stanford.edu/entries/peirce/); [SEP Abduction](https://plato.stanford.edu/entries/abduction/peirce-abduction.html)):**
  1. **Abduction (Neural Proposer):** Ampliative, fallible hypothesis generation (`Qwen2.5-Coder` / `Coconut` / AST-diffuser proposing candidate `CIR` from prose or noisy observations).
  2. **Deduction (`Z3` + `LeonardoFormal`):** Necessary derivation of non-vacuity and exact **separating predictions** $u^* \in Q_+(H_1, H_2) \cup Q_-(H_1, H_2)$.
  3. **Induction (Environment Execution / Benchmark / User Witness Query):** Empirical testing at $u^*$, committing verified truths or feeding `ViolationReport` refutations back into the bitemporal ledger and contrastive training flywheel.
- **Brandom's Semantic Inferentialism & Deontic Scorekeeping (1994; [SEP Meaning Normativity](https://plato.stanford.edu/entries/meaning-normativity/); [SEP Pragmatism](https://plato.stanford.edu/entries/pragmatism/)):**
  Meaning consists in **material inferential commitments and incompatibilities**, tracked socially via **deontic scorekeeping** (commitments and entitlements). In Leonardo:
  - A `CIR` expression's content *is* the partition of $D(u)$ into admitted and excluded states—its inferential role under `SpecFrame`.
  - $(Q_+, Q_-)$ computes the exact divergence in inferential commitments between $O$ and $N$.
  - `SupportDag` + `withdrawal_closure` + `ViolationReport` implement **deontic scorekeeping**: tracking which premises entitle an assertion (`SupportGroup`), and revoking dependent entitlements automatically when a premise fails (`collapsed_records`).
- **Pearl's Causal Hierarchy & The Causal Hierarchy Theorem ([Bareinboim et al. 2022](https://doi.org/10.1145/3501714.3501743); [`CLadder` `arXiv:2312.04350`](https://arxiv.org/abs/2312.04350)):**
  The CHT proves Level 1 (Observational), Level 2 (Interventional), and Level 3 (Counterfactual) form a strictly non-collapsing hierarchy for almost all SCMs. **Direct diagnostic for [`X-29 H2`](file:///home/kmosoti/Projects/labs/violet/experiments/X-29/scientific-decision.md) (`[OBSERVED EMPIRICAL]`):**
  - When complete CPTs were supplied on synthetic finite SCMs, Violet's causal executor achieved **`270/270`** (`30/30` mechanism flips).
  - On native `CLadder` prose, Level 2 interventions succeeded (**`30/39`** vs. `19/39` association, `15/39` direct Qwen), whereas **Level 3 individual counterfactuals collapsed (`15/33` vs. `20/33` always-No prior)**—and `X-29` explicitly found visible IV probabilities supporting both `+0.40` and `-0.20` ATE under distinct compatible mechanisms! By CHT, prose that underdetermines exogenous noise/structural equations *cannot* uniquely determine Level 3 counterfactuals without interactive or structural disambiguation.
- **Whitehead's Fallacy of Misplaced Concreteness (1925; [SEP](https://plato.stanford.edu/entries/whitehead/)):**
  Mistaking an abstract formalization (`SpecFrame`'s 8 variables, a pre-parsed CoGenT scene description, or a `LongMemEval` slice lacking `question_date` where `0` grounded queries were answered) for concrete reality itself. `X-39`'s `0.9375` `confirm` score proves reliability *on the frozen 8-observable policy domain*; projecting that certainty onto open-world robotics, ungrounded video (`X-32`), or untyped temporal memory (`X-29 H3`) without fresh empirical `LoweringBinding` checks commits Whitehead's fallacy.

---

## 3. Philosophical & Algorithmic Justification for Dialogic Separating-Witness Elicitation

When two candidate formalizations $H_1, H_2$ remain viable (e.g., `X-35` unparenthesized `A or B and C`, `X-39` `4/12` `equivalent_rewrite` competing $M$-drafts, or competing `X-29 H2/H3` causal/temporal revisions), neither silent guessing (`Direct` wrong admissions) nor passive refusal (`X-37` over-abstention) is epistemically optimal.

**Dialogic Separating-Witness Elicitation (`[CONDITIONAL INFORMATION PROPERTY + DESIGN]`):**
Compute the **minimal separating witness**
$$u^* = \arg\min_{u \in Q_+(H_1, H_2) \cup Q_-(H_1, H_2)} \mathrm{complexity}(u)$$
(minimal active constraints / canonical rounded integers via Z3 optimization or minimal Hamming-weight Boolean model) and present $u^*$ back to the user or environment as a single concrete yes/no scenario (*"Should `(role_level = 2, mfa = true, emergency = false)` be ALLOWED (`H_1`) or BLOCKED (`H_2`)?"*).

**Required Preconditions, Historical Probe Precedent (`X-06`), & Measurement Protocol:**
A 1-bit separating-witness query solves class disambiguation **only when four assumptions hold**:
1. **Oracle Accuracy:** The user/environment labels $u^*$ faithfully without misreading edge semantics.
2. **Reachability:** $u^* \in D$ represents a coherent, realistic operational scenario rather than an unmodeled corner of `SpecFrame`.
3. **Candidate-Set Containment:** The true hypothesis $O$ actually belongs to the finite equivalence classes generated by the `M` drafts (`q >= 2` must include $O$; correlated error where $O \notin \{C_1, \dots, C_q\}$ cannot be fixed by choosing among wrong options).
4. **Discrete Label Separability:** The dispute reduces to a binary admissibility choice rather than missing predicate vocabulary (`SpecFrame` extension).

- **Historical Empirical Caution (`X-06`):** Passive query probes are sensitive to action/probe geometry: `X-06` achieved **`0/36`** on `2`-action probes vs. **`32/108`** on `3`-action probes. Interactive witness elicitation must therefore be tested empirically rather than assumed to work in the wild.
- **Binding `X-41` Measurement Separation:** Autonomous multi-draft menu selection (`0` oracle queries) is primary. Any 1-query **Dialogic Witness** evaluation must run with a **branch-frozen custodian protocol** and compare explicitly against an **equal-budget random-question / baseline control**.

Why this unifies all three pillars once preconditions hold:
1. **Mathematics (Angluin $L^*$ & Teaching Dimension):** A single oracle label $\mathrm{oracle}(u^*) \in \{\top, \bot\}$ narrows the surviving hypothesis partition in **1 bit of interaction** when $O \in \{H_1, H_2\}$, replacing raw SMT/DNF inspection.
2. **Epistemology (Brandom, Lakatos, Peirce, Quine–Duhem):** $u^*$ translates abstract syntactic disagreements (e.g., scope precedence or De Morgan inversion) into **concrete material inferential commitments** (Brandom), exposes the distinguishing lemma (Lakatos), closes Peirce's Deduction $\to$ Induction loop at maximum discriminating power, and resolves Quine–Duhem/CHT underdetermination directly at the empirical boundary without hallucinating certainty.
