# Study X-40 Principal Investigator Audit & Case for Leonardo (`GPT-6.2 Astra xhigh`)

- **Reviewer:** `gpt-6.2-astra` (`model_reasoning_effort="xhigh"`, `--sandbox read-only`)
- **Codex Session ID:** `01a214cb-3c8d-7852-9085-b8999c5dbbbb`
- **Audited Checkpoints:** `26ae3e75d97062789aad175f060b9e7c2a670a99` (X-40 seal) through `db91a0913d21ea9ce36395f1947dfb55cbd504e3` (X-41 Phase-1 Harness)
- **Custody Attestation:** Strictly zero access to `prompts_confirm.json`, `prompts_x41_confirm.json`, per-item confirm prose, or private APORIA evaluator material.
- **Note:** Read-only consultation accompanying [`orthogonal-substrate-brief.md`](orthogonal-substrate-brief.md); recorded prior to finalizing `X-41` Phase-1 early-stop receipt ([`experiments/X-41/result.md`](../X-41/result.md)).

---

**PI ruling. Retain the X-40 architecture and the binding sequence `X-41 → X-42 → conditional X-43`. Reserve X-44 for a measured failure that survives those gates.** The strongest case for Leonardo is narrower than the necessity claim in H1, and more actionable. On Violet’s bounded tasks, a learned proposer has earned its place, executable checking has independently improved admission, and source grounding has failed in ways that a solver cannot detect. These results justify keeping proposal, admission, and evidence custody distinct. They do not establish a need for five independently implemented substrates, or for inference-time weight updates.

Two revisions matter. The sealed X-40 evidence is at `26ae3e75d97062789aad175f060b9e7c2a670a99`. During the audit the shared checkout advanced. The public X-41 implementation first appears at `4bffd56d26e08b1784d7d49e6477743a551b0fb3`. The audited public circuit was byte-identical at the subsequently observed `db91a0913d21ea9ce36395f1947dfb55cbd504e3`. The ledger still ended at X-40. This reconciles the operator’s report that Phase 1 is executing with the absence of a registered X-41 outcome. This was a read-only consultation. No protected prompts, confirm templates, or private APORIA material were inspected. [Sealed study ledger](/home/kmosoti/Projects/labs/violet/workflow/ledger.json) · [Binding charter](/home/kmosoti/Projects/labs/violet/experiments/X-40/decision-charter.md:7)

## 1. Technical and mathematical audit

### What survives the audit

| Proposal | Disposition | Consequence for Violet |
|---|---|---|
| Persistent concept identity with replaceable embeddings | Adopt as design vocabulary. A vector, a symbol, and an evidence revision have different identity conditions. | Key evidence and procedures by stable IDs and versioned bindings. Re-encoding can replace an index without rewriting the history it indexes. |
| Imagined, observed, and derived events have different authority | Adopt as an admission requirement. This is one of the dump’s strongest contributions. | A generated trajectory can nominate a test. A simulator run establishes what that simulator did under a bound configuration. A claim about an external event needs its own observation and source. |
| Multiple update frequencies | Retain as a descriptive model. CLS, Nested Learning/HOPE, Titans and TTT give distinct precedents in the supplied bibliography. | Inference recurrence, an episode write, a backdated correction and an offline checkpoint release need separate semantics. No measured Violet result specifies nine clocks or their frequencies. |
| Predictive error, rehearsal, or symbolic feedback can guide learning | Open hypothesis. The underlying mechanism depends on the task. | X-43 already provides a bounded test of verifier feedback against refreshed supervised training. Continuous JEPA, LeWM/ALeWM, Titans, HOPE and TTT need distinct residuals and comparators. |
| Recurrent depth, diffusion and structural adaptation | Deferred donors. Inkling-style depth reuse changes compute per token. Diffusion changes candidate generation. Neither operation alone supplies durable experience. | Compare extra passes with an equal-budget repeat or search control. An executable module needs a version, input contract, authority boundary and replay test before it can affect an accepted result. |
| Five substrates and a unified state transition | Useful decomposition of responsibilities. The number of physical stores is undetermined. | An append-only journal can implement several responsibilities. A neural memory can implement association while providing little evidence about why a fact should survive correction. Count observable capabilities and costs. |

The dump **already recognizes** coordinate drift, the need for separate evidence and permission gates, the danger of promoting imagined experience, and the omissions in its storage estimate. H3 applies where those cautions lack an executable contract. Attributing the opposite position to the proposal would weaken the audit. The external bibliography supplied with the request supports donor attribution. Violet’s measurements below provide the evidence about Violet.

### Memory arithmetic and deployment

| Payload | Exact bytes | MiB |
|---|---:|---:|
| 240,000,000 FP16 parameters | 480,000,000 | 457.76 |
| 940,000 vectors × 512 coordinates × 2 B | 962,560,000 | 917.97 |
| Combined | **1,442,560,000** | **1,375.73** |

The sum is **33.59% of physical 4 GiB** and **38.39% of Blade’s 3,584 MiB worker cap**. The G15 specification records about 7.1 GiB visible host RAM, a separate **5 GiB worker RAM limit**, zero swap, and its own current-boot qualification. Blade has exactly **16,000,000,000 host bytes**, zero swap, a **3,758,096,384-byte** kernel device cap, and a zero-retained-VRAM requirement. Moving embeddings to host memory changes which limit bears the cost. [G15 isolation specification](/home/kmosoti/Projects/labs/violet/experiments/X-34/g15-isolation-spec.md:14) · [Blade workstation policy](/home/kmosoti/Projects/labs/violet/research/workstation.md:5)

X-39’s Q8_0 `x39-15b-full-k1` reached a **sampled serving peak of 1,935.92 MiB**, with F32 runtime and paged attention off. It left 1,648.08 MiB under the Blade cap in that run. If the entire proposed FP16 payload were added concurrently and incrementally, the arithmetic remainder would be **272.35 MiB**. That calculation is a stress case. A replacement core, host index, and selectively loaded cache have different peaks. [X-39 serving measurement](/home/kmosoti/Projects/labs/violet/experiments/X-39/result.md:39)

The omitted quantities are large enough to change the decision.

| Conditional configuration | Additional or total footprint |
|---|---:|
| Full 240M training with FP16 weights and gradients and two FP32 Adam moments | **2,746.58 MiB total** before activations |
| Same with an FP32 master copy | **3,662.11 MiB total**, already above Blade’s cap |
| No-master training case plus the entire FP16 vector store on GPU | **3,664.55 MiB total** before activations |
| Batch 1, 24 layers, 2,048 tokens, head width 64, FP16 KV | **48 MiB** with four KV heads, **144 MiB** with twelve |
| One retained width-768 FP16 activation per token per layer in that example | **72 MiB**. A naïvely retained twelve-head attention matrix across all layers adds **2,304 MiB** |
| 32 four-byte base-layer HNSW neighbor slots per stored vector | **114.75 MiB** before upper layers, labels, allocator overhead, build scratch and vector payload |
| FP32 fast memory plus momentum for one \(d\times d\) matrix | \(8d^2\) bytes per stream and module. At 24 modules this is **48 MiB** for \(d=512\), **768 MiB** for \(d=2048\), or **3,072 MiB** for \(d=4096\). An MLP with two such matrices doubles those figures before gradients. |

These are reproducible conditional calculations, not a measured configuration of the proposed 240M core. A credible fit receipt needs exact placement and dtypes, sequence length, number of streams, writable fast state, peak host and kernel device bytes during **update and inference**, end-to-end latency, and teardown. A 33.6% payload ratio settles none of those.

### Stability of a Titans-style update

Write \(a=1-\alpha\). For a fixed quadratic loss, constant scalar gates, and an eigenvalue \(\lambda\) of its symmetric Hessian, put \(q=\gamma\lambda\). Around a stationary point, the homogeneous update in that eigenmode has matrix

\[
\begin{pmatrix}M_t\\ S_t\end{pmatrix}
=
\begin{pmatrix}a-q&\eta\\-q&\eta\end{pmatrix}
\begin{pmatrix}M_{t-1}\\S_{t-1}\end{pmatrix}.
\]

Its characteristic polynomial is \(z^2-(a+\eta-q)z+a\eta\). The exact strict Schur conditions are

\[
|a\eta|<1,\qquad
-(1-a)(1-\eta)<q<(1+a)(1+\eta)
\]

for **every** eigenmode. This gives exponential stability in the stated fixed linear system. It does not give a one-step Euclidean contraction for an arbitrary nonlinear memory.

Even testing each instantaneous spectrum can miss a failure. Take \(a=\eta=.9\) and alternate \(q=.1,3.5\). Each fixed update has spectral radius .9. In the equivalent second-order recurrence the alternating traces are \(+1.7,-1.7\), and the two-step product has an eigenvalue approximately **−4.3595**. A time-varying implementation needs a uniform argument, such as a common contractive norm, or a separately enforced bound on the state.

A weaker bound has direct engineering value. If \(|\eta_t|\le\bar\eta<1\), \(|1-\alpha_t|\le\bar a<1\), and \(\|\gamma_t\nabla\ell_t\|\le B\), successive geometric bounds give

\[
\limsup\|S_t\|\le\frac{B}{1-\bar\eta},\qquad
\limsup\|M_t\|\le\frac{B}{(1-\bar\eta)(1-\bar a)}.
\]

With \(\eta=.9,\gamma=.01,\alpha=0\), even a constant unit update of one sign drives \(M_t\) approximately \(0.1t\). With \(\alpha=.001\) the same forcing approaches magnitude 100. Clipping and forgetting can bound memory while a stream of false but consistent observations still drives it toward the wrong association. Numerical stability and evidence integrity require different tests.

### Surprise, utility and coordinate drift

**Admission.** For unit weights, an unsupported event with \((S,R,I,C,H)=(1,1,1,0,0)\) scores 3. A well-sourced routine correction with \((0,1,0,0,0)\) scores 1. More generally, if an authentic observation and its fabricated counterpart have the same five features, every choice of weights ties them. No threshold on those features separates the pair. The dump’s proposed hard gates resolve this specific objection **if** origin, permission, scope, version and required witness are independently checked before a write. Use \(U\) to rank eligible investigations or updates. Return a distinct disposition when a required check is unknown. Even among eligible writes, two near-duplicate observations can each score 1 in isolation and displace an independent observation worth .9 under a two-slot budget. Estimated information gain needs a conditioning set.

**Prediction.** \(\delta_t=\|E_\phi(x_{t+1})-P_\theta(z_t,a_t)\|^2\) measures the discrepancy of a specified encoder and predictor. A large value can arise from a changed encoder, sensor noise, a misspecified action, or a genuine world change. A small value can coexist with complete loss of a decision-relevant feature. Let \(U,V\) be independent standard Gaussians preserved across two views, with the required decision \(\mathbf1[U>0]\). Keeping \(U\) or keeping \(V\) can give the same Gaussian regularization and zero copy-prediction loss. Their best decision accuracies are 100% and 50%. An independently specified endpoint is indispensable.

**Rotation.** Let \(Z=E_\theta(X)\), \(u\) be uniform on the unit sphere, and let \(d\) compare a projected marginal to \(\mathcal N(0,1)\). For the population projection objective and any \(R\in O(d)\),

\[
\mathbb E_u\,d(\mathcal L(u^\top RZ),\mathcal N(0,1))
=
\mathbb E_u\,d(\mathcal L((R^\top u)^\top Z),\mathcal N(0,1))
=
\mathbb E_u\,d(\mathcal L(u^\top Z),\mathcal N(0,1)).
\]

At an exactly spherical Gaussian target even the full latent law is unchanged. A fixed finite sketch on a non-isotropic empirical sample can give different numerical losses after rotation. That fact supplies no persistent coordinate identity. If the predictor co-rotates as \(P'(Rz,a)=R P(z,a)\), squared prediction error is also unchanged. An old cache or a frozen linear readout can nevertheless fail completely, for example under a sign flip of its decision coordinate. Record the encoder and preprocessing hashes on every embedding. Test paired anchors and downstream decisions across revisions, including held-out anchors; re-encode or invalidate incompatible entries. MixSIGReg or increased capacity earns an alignment claim only through such a test.

**Snapshots.** The notation \((y_t,\mathcal S_{t+1})=F(\mathcal S_t,x_t,b_t)\) is a reasonable interface. Reproducibility requires the identities behind \(\mathcal S_t\) and \(b_t\), including model, adapter, encoder, index, evidence cut, source policy, procedure version, RNG and actual stopping rule. Branches may read one snapshot and still produce conflicting writes. Stage candidate writes separately and revalidate their read versions and authority at commit. Snapshot isolation alone does not prevent write skew, establish factual truth, or make an irreversible fast-weight change retractable.

## 2. The evidence-backed case for Leonardo

### What the implementation establishes

| Boundary | Observed implementation | Assurance limit |
|---|---|---|
| Identity and scope | `SpecFrame` binds version, predecessor, sorts/observables, source authority and scope, reachable domain, and verification policies. `LoweringBinding` binds source and frame roots, CIR, compiler identity, public-variable map, polarity/width/overflow, auxiliaries, projection, query and assumptions. | A digest identifies the asserted binding. A mistaken lowering can be identified perfectly. The X-41 hot path uses the fixed CIR/domain and digests; it does not instantiate the whole general frame ceremony on every pair. [Frames and bindings](/home/kmosoti/Projects/labs/violet/crates/leonardo-core/src/frames.rs:87) · [X-41 pair check](/home/kmosoti/Projects/labs/violet/crates/leonardo-lexical/src/x41/quotient.rs:93) |
| Directional change | For old \(O\), new \(N\), domain \(D\), \(Q_+=D\land N\land\neg O\) and \(Q_-=D\land O\land\neg N\). Results `(UNSAT, UNSAT)`, `(UNSAT, SAT)`, `(SAT, UNSAT)`, `(SAT, SAT)` distinguish equivalence, strict refinement, strict relaxation and incomparability. An unknown direction leaves a partial result. | This is an exact set-theoretic partition for the declared predicates and domain. Domain inhabitation and guarded non-vacuity are separate obligations. A replayed SAT model explains a concrete difference inside the frame. [Classification](/home/kmosoti/Projects/labs/violet/crates/leonardo-core/src/frames.rs:245) |
| Independent executable checks | `Z3Session` reuses the declared domain, scopes queries and replays concrete SAT assignments. An UNSAT query digest identifies the query. `DifferentialEngine` checks Boolean proofs through Varisat and replays Boolean models. At X-41, `BoolProjection` enumerates attainable per-scalar patterns and equivalence merges require Boolean agreement. | The old X-40 pairwise projection admitted unreachable combinations, even without `!=`. The repair covers the current finite product CIR. Cross-variable domain constraints would need a new argument. Agreement can still inherit a common compiler or source error. [Z3 session](/home/kmosoti/Projects/labs/violet/crates/leonardo-verify/src/z3_pool.rs:194) · [Boolean proof and replay](/home/kmosoti/Projects/labs/violet/crates/leonardo-verify/src/ceremony.rs:28) · [Repaired projection](/home/kmosoti/Projects/labs/violet/crates/leonardo-lexical/src/cir/bool_proj.rs:51) |
| Proposal admission | `admit_draft_session` distinguishes proposal statuses. Witness admission checks reachability of \(D\land pre\), \(D\land pre\land rule\), and \(D\land pre\land\neg rule\), runs the Boolean check, and applies visible-source audits. | The source audits include heuristics. Some unary errors become non-vacuity rejection, and some source-check errors are suppressed. A structurally accepted rule can still express the wrong intention. [Pooled admission](/home/kmosoti/Projects/labs/violet/crates/leonardo-lexical/src/admission/pooled.rs:56) |
| Menus and questions | `QuotientOutcome` records semantic classes, separating witnesses, abstention votes, rejections, timing and disagreement. `DialogicQueryPlan` freezes the witness question, a random legal comparator, the two answer branches and fallback before scoring. | Three drafts in one wrong class yield no semantic choice. The dialogic scorer can use a one-bit fixture oracle on groundable cases. This is a separately budgeted, assisted endpoint. A real respondent can lack the fact, decline, or find the question inapplicable. [Quotient](/home/kmosoti/Projects/labs/violet/crates/leonardo-lexical/src/x41/quotient.rs:63) · [Frozen dialogic branches](/home/kmosoti/Projects/labs/violet/crates/leonardo-lexical/src/x41/dialogic.rs:132) |
| Evidence and historical state | `crates/leonardo-verify/src/support.rs` **already exists**. It computes static positive support. Alternative groups are OR, premises within one group are AND; an explicit empty foundation and an absent group have different meanings. | X-42 must version assertions **and support links** on valid and transaction time. The X-40 KB repair and its 4,200-barrier parity test establish static closure evidence. Historical-as-of correctness, crash recovery and temporal SQL/Rust parity remain prospective. [Static support](/home/kmosoti/Projects/labs/violet/crates/leonardo-verify/src/support.rs:32) · [Temporal obligation](/home/kmosoti/Projects/labs/violet/experiments/X-40/mathematics.md:94) |

The dump’s `Concept` can therefore be an **aggregate view**. `id` maps to a stable node identity, `relations` to typed graph edges, `evidence` to versioned source/support references, `constraints` to the scoped frame and CIR, and `revision` to a pinned graph or evidence revision. `representations` should contain derived, encoder-versioned references. `procedures` should reference versioned executable contracts. Neither reference grants authority to change the underlying fact. The code has a `CanonicalStateGraph` and a proposal-ordering interface; it does not implement the proposed all-purpose `Concept` or continuous plasticity scheduler. The core reducer also permits some `Unknown` proposals to advance bookkeeping while preserving authority, so a claim that every state transition is a proof-checked factual write would be inaccurate. [Core graph](/home/kmosoti/Projects/labs/violet/crates/leonardo-core/src/graph.rs:85) · [Reducer](/home/kmosoti/Projects/labs/violet/crates/leonardo-core/src/core.rs:135)

Of the five proposed substrates, **symbolic** and **executable** have direct implementations, **episodic** has receipts and static support with temporal behavior gated at X-42, **latent** is a candidate representation or future perceptual lowering, and **inference-time plastic neural state** remains experimental. Working state and menu branches can be ephemeral. Evidence admission follows a source event. Embedding migration follows an encoder revision. X-43 changes core parameters on `Split::Train`. Structural change needs a new reviewed implementation. These are sufficiently distinct contracts without committing to nine physical clocks.

### The empirical record

The sealed ledger contains **41 studies: 17 complete, 20 not promoted, three pilot-verified, and one waiting**. “Complete” includes completed negative decisions. The following census gives the discriminating count, comparison or resource measurement for each study. Denominators belong to their own endpoint. [Study ledger](/home/kmosoti/Projects/labs/violet/workflow/ledger.json) · [KB record manifest](/home/kmosoti/Projects/labs/violet/knowledge/records/manifest.json)

| Study | Recorded result |
|---|---|
| X-00 | Six CUDA qualification trials. Hard limit 3,584 MiB, observed peak 3,737,103,840 device bytes, release verified. Qualification is current-boot-specific. |
| X-01 | Both backends passed FP32 CPU parity. Warm **16-update trial** medians were 5.72–6.03 ms Candle and 29.67–30.17 ms Burn. Burn used fewer peak device bytes and won short end-to-end runtime. |
| X-02 | Fixture construction yielded 6,548 traces, 23,464 steps, 864 transitions, 621 disjoint normalized groups, and 60 balanced groups each for train, tune and matched holdout. |
| X-03 | Five seeds, 697 holdout cases. Latent model **−13.05 pp** against lookup, 95% CI [−14.84, −11.26], MAC match within 0.53%. |
| X-04 | Five seeds, 123 cases. Masked model −12.43 pp against grammar, −13.34 pp at an equal 1 ms deadline. |
| X-05 | One-call 31.43%, sequential 31.56%, independent categorical 33.19%, grammar 44%. Warm proposal-plus-validation p95 ranged from 7.8 μs for grammar to 46.3 μs for categorical. |
| X-06 | Pilot. Exact continuity 4,024/7,776 against 1,645 independent. Public references improved on HMM; learned energy lost 1.53/0.33 pp on its two comparisons. |
| X-07 | Latent shortlist 37.22%, table 38.32%, grammar 44%. Shortlist oracle 51.42%, full oracle 91.79%. 2,460 exact replays. |
| X-08 | Old-task accuracy 78.84% uniform replay and 23.09% FIFO. The 16.40 pp acquisition loss missed the joint gate. Sixty restored descendants replayed exactly. |
| X-09 | Closure over 216 reservoir transitions, concrete unit-motion counterexample, six of 54 long rotor groups tested, cap-nine query Unknown, four report mutations rejected. |
| X-10 | 1,134 cases, 486 accepts per arm. Arrival order produced 222 false accepts; the scoped and indexed revised arms tied at zero. |
| X-11 | All 60 feasible cases converged. Guarded arm had zero indeterminate and zero decreasing cases against 130/35 basic across 72 episodes. Lost acknowledgments recovered 12/12 with zero extra writes. |
| X-12 | 480 per arm. Fixed policy produced 192 unauthorized and 33 invalid outcomes; both scoped arms produced zero of each. Typed quality gain missed. |
| X-13 | Original integration remains waiting. Expedition witness arms chose 100/100 with 75 certificates; verdict-only chose 68 with 48 certificates. Comparative expedition results appear below. |
| X-14 | Pilot. Synthetic endpoints at 24/24 for both arms with 42 typed versus 192 BM25 records. Real-query global BM25, scoped BM25 and one-hop were 3/8, 4/8 and 4/8. |
| X-15 | Alternating 236/256, synchronous 237/256, BFS 256/256. Missed +5 pp. |
| X-16 | Unary, pair and nonlinear arms 103/128, 102/128 and 99/128, with reported times 120.268, 159.809 and 129.607 ms. Contaminated prototype superseded. |
| X-17 | Paired and reconstruction embeddings each **0/192** on the endpoint. Exhaustive reference 192/192. |
| X-18 | Grammar 103/144 on the full endpoint and 144/144 on public examples. Diffusion seeds reached 10/144, 8/144 and 10/144. |
| X-19 | Exact 26-bit arm 720/720. Two of three seeds passed per 30-bit learned strategy; the third reached 630/720 and 693/720. |
| X-20 | Float, Q6 and exact each 96/96 at five passes. Reset and all three-pass arms scored zero. |
| X-21 | Offline references and negatives agreed under independent replay. The separate public CPU timing was 2.116009 s and 110,751,744 peak host bytes. |
| X-22 | 16/16 selected MultiPL-E Rust classifications independently reproduced. |
| X-23 | Grammar and learned each 28/32. Native candidate added no coverage over grammar-8. Separate 37-function diagnostic reached 35/37 for Open-dCoder versus 31 passes and two failures for the selective policy. |
| X-24 | A gain edit reproduced all 37 margin shifts within \(2.74\times10^{-6}\). Both native arms stayed 31/37 and log loss worsened from .32528 to .33261. |
| X-25 | A parameter edit reproduced 73 margins. All three arms reached 22/30. One target fix and one break, \(p=.75\). |
| X-26 | 14 bundles, 22 checkpoints, 2,686 tensors, 644 typed replays. Concurrent CPU peaks 2.02/4.80 GB. Factuality failed for NCM XSum; four unique arithmetic successes for CODI. |
| X-27 | Nineteen native systems plus Text8, 46 observations. Only the CRAM Sudoku pair ranking and LeWM logged forecast passed both primary gates. No cross-module maze gain. |
| X-28 | Preregistration completed. Subsequent X-29 comparison retained the incumbents. |
| X-29 | All four hypotheses failed controls. Privileged CoGenT **16/16** versus raw **4/16** on the same dev task. Temporal policies read 29,491–32,588 B against a 4,096 B cap, lacked `question_date` parity, and reached 1/60. These results cannot rank competent bitemporal engines. |
| X-30 | Pilot. Correction parity 32/32. On 18 external videos, four-endpoint tracking was 16 for SAM2, 15 for redetection, 17 reference. LeWM’s scoped comparison to pixel geometry was −.06357 IoU. Later geometry replication gained .0057 over fixed with a CI crossing zero. |
| X-31 | Six films. Local flat/journal each 0/24 publisher, 1/24 versus 0/24 creator. Native journal 25/64 versus flat 23/64. Zero eligible withdrawals; 115/115 CUDA reports. |
| X-32 | Local 2/24 per arm versus hosted 17/24. All 11 archived verdicts replayed, yet structural matching admitted irrelevant and contradictory reports. Only **2/7** literal quotations supported the entire associated claim. |
| X-33 | Five Lean proofs, zero `sorry` or custom axioms, two negative examples rejected. Nine of nine scoped KB/storage checks. |
| X-34 | At 2,000 ms, B0-reduced, H-cheap and oracle each 64/64 on dev and confirm. Short-deadline oracle headroom did not create headroom at the primary deadline. |
| X-35 | Neural arm 29/64 against B0 32/64, 9/44 groundable, 23 wrong admissions, both safety strata 10/10. On frozen drafts, Witness plus non-vacuity improved **13/64 to 29/64**, \(p=.000015\), with zero observed false rejections. Measured device peaks 462.30–1,689.29 MiB. |
| X-36 | No promotion. Stopped before GPU execution because X-34 supplied no 2 s headroom. |
| X-37 | 0.5B LoRA train peak 3,087.92 MiB, zero retained. Confirm 30/64, 10/44 groundable, 12 wrong admissions, 22/44 groundable abstentions, p95 510.5 ms versus 916.8 ms for the zero-shot 1.5B comparison. Missed B0’s 32/64. |
| X-38 | 1,664 dev and 1,664 confirm trials, zero observed soundness failures. H-bcp reached 62/64 at 250 and 500 ms, selector p95 .255 ms. Learned selector reached 64/64, \(p=.25\) against H-bcp. Deterministic arm promoted. |
| X-39 | Promoted 1.5B Q8_0 at the registered 10 s endpoint. **60/64 overall, 40/44 groundable, 20/20 controls, zero groundable abstentions, four wrong admissions**. Boundary and conditional each 16/16, rewrites 8/12. Against B0+Witness, 28 wins, zero losses, 36 ties, \(p=2^{-28}\). Warm confirm p95 **1,014.6 ms**, **1,935.92 MiB**, zero retained. Groundable coverage at 500 ms was 0/44. Colab training peak 5,968 MiB, 1.29 CU, zero active assignments at exit. |
| X-40 | Charter and KB audit completed. Historical projection, support and reward counterexamples retained. Final KB contained 1,032 records, 880 live, 152 collapsed, 72 directly revoked, zero needing review. Exact historical lookup 914/914, surviving original lookup 763/763, successor navigation 52/52. On 36 queries over 12 intents, sufficient-evidence recall .4167→.6667, nDCG .2004→.3204 and obsolete hits 14→0. Static SQL/Rust closure agreed across 4,200 barriers. Failed Round 1 remains historical via `EL-1072`. |

The reasoning expedition supplies an independent reason to care about semantics. Two warehouse modes tied on **1,952 released judgments**, yet two of eight exhaustive valuations separated them. On fresh composition roots, the primary unambiguous endpoint improved **7/20 to 13/20**, six wins and zero losses, \(p=.015625\); all four ambiguous roots were withheld together. The full-language check on 43 admitted cases identified 19 identical trees, two equivalent automata and 22 replayable distinctions. Generalization remained uneven. On fresh CleanUp arbitration, native scored 17/24, both reviewers 18/24, and even the known-label portfolio reached only 20/24 against a target of 21. Five wrong proposals passed at least one review. [Fresh warehouse composition](/home/kmosoti/Projects/labs/violet/experiments/reasoning-expedition/constraint-grounding/temporal/composition-fresh-result.md) · [CleanUp arbitration](/home/kmosoti/Projects/labs/violet/experiments/reasoning-expedition/constraint-grounding/temporal/cleanup-arbitration-result.md) · [X-39 receipts](/home/kmosoti/Projects/labs/violet/knowledge/records/wave4_x39.json) · [X-40 KB audit](/home/kmosoti/Projects/labs/violet/experiments/X-40/kb-ablation-audit.md)

### The architectural claim and its falsifier

1. **Some distinctions are informationally necessary.** Suppose two histories yield identical accessible state and current input but require opposite answers because the authority, correction time, or operative source differs. Every deterministic answerer returns the same answer on both. Under equal priors a forced randomized answer is correct on at most half on average. Abstention can preserve integrity at the cost of coverage. This proves a requirement to preserve or obtain a distinguishing fact. It leaves open whether a journal, graph, retrieved record, or learned representation carries it.
2. **Formal equivalence closes one real failure mode under stated assumptions.** On an inhabited bound domain, sound answers to both directional queries settle equality of the two admitted predicates. A concrete separating witness defeats a false equivalence even if both descriptions sound similar. X-35 isolates the utility of the admission mechanism on fixed drafts. X-39 separately shows that a learned proposer can contribute substantial coverage within the deployment envelope. Together these results justify the division of labor.
3. **Semantic fidelity is a different obligation.** Let all admissible training observations satisfy `mfa == verified`. Both predicates take both truth values there and are equivalent there. They can disagree in deployment. Two solvers, perfect proof replay and a stable hash can all agree about the restricted frame. The discriminating test is an independently authored source intervention, or two matched worlds with identical public observables and opposite required decisions. X-29, X-32 and CleanUp show this concern is operational. [X-40 frame and grounding audit](/home/kmosoti/Projects/labs/violet/experiments/X-40/astra-review.md:49)
4. **Historical correction has a conditional proof obligation.** At a fixed \((t_v,t_t)\), filter both assertions and support memberships by their valid and transaction intervals, then evaluate positive support. If appending a correction with transaction time later than \(t_t\) leaves all earlier visible rows and memberships identical, induction over the support DAG preserves the earlier answer. Updating an old support link in place breaks the premise. X-42 must demonstrate this through append, backdating, restart, duplicate delivery and full recomputation. A date-aware journal can satisfy the same property and wins the architecture decision if it matches the graph.

Thus **H1 is sustained as a bounded functional claim** about admission, distinguishable evidence and revision. Universal architectural necessity remains open. **H2 governs the queue** because Violet has both strong cheap baselines and multiple negative donor results. **H3 is established for specific mathematical implications and historical failure cases**; its incidence in any future plastic system remains to be measured. A cheaper implementation achieving the same integrity, coverage, correction and cost endpoints would falsify the claimed need for Leonardo’s particular implementation on that domain.

## 3. Experiment and knowledge-ledger integration

### Preserve the existing epistemic record

The KB’s scientific roles and its storage types differ. `measured finding`, `bounded proof`, `negative constraint`, `current policy`, `open hypothesis`, `design vocabulary`, `risk`, and historical observation describe how a reader may use material. They are **not arbitrary `kind` values accepted by a v2 shard**. The actual shard holds attempts, metric cells, analyses, epistemic lineage, support structures, storage bundles and supported overlays. Local sources, findings, decisions, ordinary edges and experiment cards enter through `knowledge/review.json`. SQL derives strata from structural records and dispositions. An `unknown/scoped_only` analysis remains an untested analysis; giving it the title “hypothesis” does not create an imported `Hypothesis` node. [Review registry](/home/kmosoti/Projects/labs/violet/knowledge/review.json) · [Schema](/home/kmosoti/Projects/labs/violet/knowledge/schema.sql) · [KB colloquium](/home/kmosoti/Projects/labs/violet/experiments/X-40/astra-kb-colloquium.md)

The current imported claim dispositions are as follows. Original verdicts remain available historically.

| Claim | Imported verdict | Current disposition and successor or support |
|---|---|---|
| C-001 | contradicted | falsified, F-01 |
| C-002 | contradicted | falsified, F-05 |
| C-003 | unsupported_generalization | retracted, AN-X40-KB-EPISTEMIC-ABLATION |
| C-004 | supported_primary | **live**, S-P06, scoped constrained iterative masked diffusion |
| C-005 | unsupported_transfer | retracted, F-65 |
| C-006 | contradicted_as_general_rule | falsified, AN-X33-FORMAL-AND-KB |
| C-007 | unsupported_generalization | retracted, AN-X11-INCOMPLETE |
| C-008 | unsupported_architecture | retracted, AN-X08-REPLAY |
| C-009 | conflicts_with_user_direction | superseded, S-U01 |
| C-010 | conflicts_with_repo | superseded, S-R05 |
| C-011 | unsupported | superseded, F-183 |
| C-012 | supported_conditional | **live**, alternative documentation supports S-T03 or S-T04 |
| C-013 | contradicted | falsified, S-R01 |
| C-014 | contradicted | falsified, S-R05 |
| C-015 | unsupported | retracted, AN-X10-CAUSAL-LOSS |
| C-016 | unsupported | retracted, AN-X01-BACKEND |

**All D-001 through D-010 are superseded.** D-001, D-003, D-004, D-005, D-006, D-009 and D-010 point to `V-D-X40-ASTRA-CHARTER`. The other three carry substantive boundaries this proposal must preserve.

- **D-002 → F-184.** Tesseract/Leonardo concerns trainable models, memory and formally grounded synthesis. Metron owns tool orchestration and worker scheduling. An evolving executable graph is a research connection, with no new project-identity or integration decision.
- **D-007 → F-186.** `Proved`, `Refuted`, `Tested`, and `Unknown` refer to a specified property, finite abstraction or domain, and checker identity. A successful solver call cannot certify a source interpretation.
- **D-008 → F-187.** Telemetry is qualified by source coverage. Incomplete evidence can require `Unknown`. Arrival order does not establish causality, and observation confers no host-actuation authority.

`F-183` is the current worker policy. `F-185` establishes the existential failure of structural admission to guarantee independent semantics. Its alternative CleanUp and X-32 supports should remain independent. No part of this consultation warrants withdrawing them. [Curation shard](/home/kmosoti/Projects/labs/violet/knowledge/records/wave5_kb_curation.json) · [X-40 analyses and charter support](/home/kmosoti/Projects/labs/violet/knowledge/records/wave5_x40.json)

### Exact draft KB records

**ID allocation.** At the seal the highest finding was `F-187`, the highest lineage sequence was **1072**, and `EL-1073` is the next append. `EL-034` and `EL-035` are historical links; using the numerical hole at 36 would break append chronology. `analysis_id`, `source_id` and support-group IDs use globally checked descriptive identifiers, not a single numeric counter. The three analysis IDs, two consultation source IDs, three lineage IDs and named support groups below were checked for collisions. `F-188`, `C-017`, `D-011`, and `H-011` are numerically unused in their respective series. This proposal consumes none of them. The imported snapshot has no supported shard path for adding an arbitrary claim, hypothesis or risk node.

**Role assignment for the captured consultation.** H1, H2 and H3 remain open research propositions. The five stores, `Concept`, clocks and snapshots are design vocabulary. Unsupported writes, coordinate migration, self-citation and correlated semantic error are risks. The rotation and stability results are mathematical deductions under the assumptions in §1; the draft records no independently checked proof receipt for them. X-03/X-17/X-29/X-32 and the historical X-40 counterexamples supply scoped negative constraints. Existing findings, the charter and the actual source revisions supply measured findings, policy and historical observations. This preserves a queryable distinction between existing evidence and the questions it motivates.

**Proposed `knowledge/review.json` source additions.** These two paths are proposed capture destinations. Register them only after the actual UTF-8 artifacts exist there. Keep the operator’s original brief and bibliography distinct from the PI response.

```json
[
  {
    "id": "V-X40-ORTHO-BRIEF",
    "title": "Orthogonal cognitive-substrate proposal and supplied bibliography",
    "url": "experiments/X-40/orthogonal-substrate-brief.md",
    "kind": "research design specification",
    "scope": "Operator-supplied architecture proposal, donor attributions, resource estimate and A-G experiment sketch.",
    "caveat": "Source for the proposal and its stated concessions. Contains no Violet candidate result.",
    "year": 2026
  },
  {
    "id": "V-X40-ORTHO-PI",
    "title": "PI consultation on cognitive substrates and Leonardo admission",
    "url": "experiments/X-40/orthogonal-substrate-pi.md",
    "kind": "prospective research protocol",
    "scope": "Bounded deductions, revision-specific source audit, disposition of H1-H3 and a conditional post-X-43 protocol.",
    "caveat": "Read-only consultation. Proposed experiments, thresholds and records require registration. No new scored campaign.",
    "year": 2026
  }
]
```

**Proposed v2 shard.** A `refines/scoped_only` link records the relationship and leaves the older target live. The support groups document why the question is well posed. They confer no performance verdict. All realized sample sizes are zero.

```json
{
  "schema": "violet/kb-records-shard/v2",
  "shard_id": "wave5-x40-orthogonal-consultation-v1",
  "attempts": [],
  "metric_cells": [],
  "analyses": [
    {
      "analysis_id": "AN-X40-ORTHO-ADMISSION",
      "study": "X-40",
      "challenger_arm": "source-bound typed admission and directional replay",
      "control_arm": "same frozen proposals with matched cheaper admission",
      "cohort_id": "prospective-independent-grounding-and-correction",
      "cluster_unit": "independent world root",
      "n_clusters": 0,
      "budget_id": "prospective-matched",
      "estimand": "H1: incremental integrity and correct coverage conditional on an adequate frame and independently observed source.",
      "point_delta": null, "ci95_low": null, "ci95_high": null, "p_value": null,
      "multiplicity_family": "x40-orthogonal-consultation",
      "canonical_status": "unknown", "disposition": "scoped_only"
    },
    {
      "analysis_id": "AN-X40-ORTHO-ECONOMY",
      "study": "X-40",
      "challenger_arm": "trigger-specific plastic donor",
      "control_arm": "strongest matched retrieval or symbolic incumbent",
      "cohort_id": "prospective-continual-world",
      "cluster_unit": "independent world root",
      "n_clusters": 0,
      "budget_id": "prospective-matched",
      "estimand": "H2: donor gain and cost after ordered X-41, X-42 and conditional X-43 dispositions.",
      "point_delta": null, "ci95_low": null, "ci95_high": null, "p_value": null,
      "multiplicity_family": "x40-orthogonal-consultation",
      "canonical_status": "unknown", "disposition": "scoped_only"
    },
    {
      "analysis_id": "AN-X40-ORTHO-INTEGRITY",
      "study": "X-40",
      "challenger_arm": "hard evidence admission and version-bound derived state",
      "control_arm": "same proposed updates ranked by utility alone",
      "cohort_id": "prospective-independent-semantic-interventions",
      "cluster_unit": "independent world root",
      "n_clusters": 0,
      "budget_id": "prospective-matched",
      "estimand": "H3: unsupported admission, incorrect correction, or stale-coordinate use under controlled interventions.",
      "point_delta": null, "ci95_low": null, "ci95_high": null, "p_value": null,
      "multiplicity_family": "x40-orthogonal-consultation",
      "canonical_status": "unknown", "disposition": "scoped_only"
    }
  ],
  "epistemic_lineage": [
    {
      "edge_id": "EL-1073", "seq_order": 1073, "as_of": "2026-11-25", "actor": "Astra",
      "source_id": "AN-X40-ORTHO-ADMISSION", "source_kind": "analysis",
      "relation": "refines", "target_id": "AN-X40-BOOLPROJ-SIGNED-EQ-AUDIT", "target_kind": "analysis",
      "target_disposition": "scoped_only",
      "reason": "Separates the historical projection counterexample, the later finite-domain repair, and the independent semantic binding obligation.",
      "reopen_trigger": "A replayable discrepancy in the bound domain or an independently witnessed source mismatch.",
      "evidence_path": "experiments/X-40/orthogonal-substrate-pi.md"
    },
    {
      "edge_id": "EL-1074", "seq_order": 1074, "as_of": "2026-11-25", "actor": "Astra",
      "source_id": "AN-X40-ORTHO-ECONOMY", "source_kind": "analysis",
      "relation": "refines", "target_id": "V-D-X40-ASTRA-CHARTER", "target_kind": "node",
      "target_disposition": "scoped_only",
      "reason": "Defines a prospective donor comparison after documented charter dispositions and a mechanism-specific residual.",
      "reopen_trigger": "A documented post-gate residual passes the X-44 opening rule.",
      "evidence_path": "experiments/X-40/orthogonal-substrate-pi.md"
    },
    {
      "edge_id": "EL-1075", "seq_order": 1075, "as_of": "2026-11-25", "actor": "Astra",
      "source_id": "AN-X40-ORTHO-INTEGRITY", "source_kind": "analysis",
      "relation": "refines", "target_id": "AN-X40-RLOO-REWARD-CONJUNCTION-GAMING", "target_kind": "analysis",
      "target_disposition": "scoped_only",
      "reason": "Extends the question about scalar proxy incentives to update priority while preserving the original reward counterexample.",
      "reopen_trigger": "A frozen comparison can separate hard source admission from scalar prioritization.",
      "evidence_path": "experiments/X-40/orthogonal-substrate-pi.md"
    }
  ],
  "support_groups": [
    {"group_id":"SG-AN-X40-ORTHO-ADMISSION","record_id":"AN-X40-ORTHO-ADMISSION","rationale":"The PI formulation and existing semantic insufficiency finding motivate this comparison."},
    {"group_id":"SG-AN-X40-ORTHO-ECONOMY","record_id":"AN-X40-ORTHO-ECONOMY","rationale":"The proposal, charter and measured incumbent define the deferred comparison."},
    {"group_id":"SG-AN-X40-ORTHO-INTEGRITY","record_id":"AN-X40-ORTHO-INTEGRITY","rationale":"The original hard-gate concession, PI counterexamples and prior reward audit define the risk."}
  ],
  "support_group_members": [
    {"group_id":"SG-AN-X40-ORTHO-ADMISSION","premise_id":"V-X40-ORTHO-PI"},
    {"group_id":"SG-AN-X40-ORTHO-ADMISSION","premise_id":"F-185"},
    {"group_id":"SG-AN-X40-ORTHO-ECONOMY","premise_id":"V-X40-ORTHO-BRIEF"},
    {"group_id":"SG-AN-X40-ORTHO-ECONOMY","premise_id":"V-X40-CHARTER"},
    {"group_id":"SG-AN-X40-ORTHO-ECONOMY","premise_id":"AN-X39-15B-FLYWHEEL-VS-B0-WITNESS"},
    {"group_id":"SG-AN-X40-ORTHO-INTEGRITY","premise_id":"V-X40-ORTHO-BRIEF"},
    {"group_id":"SG-AN-X40-ORTHO-INTEGRITY","premise_id":"V-X40-ORTHO-PI"},
    {"group_id":"SG-AN-X40-ORTHO-INTEGRITY","premise_id":"AN-X40-RLOO-REWARD-CONJUNCTION-GAMING"}
  ],
  "storage_bundles": []
}
```

The three analysis identities and three exact source/target relationships were exercised in an isolated in-memory SQLite copy with foreign keys enabled. Integrity check returned `ok`, foreign-key violations were empty, the three refinements appeared, and no target was revoked. That check covers the SQL shapes and relationships. A full artifact/index build requires the two future source files and final shard bytes. The manifest entry must use the actual repo-relative shard path, byte count and SHA-256 of those final bytes. No prospective digest should be entered as a receipt.

### Binding gates and minimum instrumentation

| Gate | Settlement and stop rule |
|---|---|
| **X-41** | Freeze K1 inside the three-draft menu. In the single prespecified check, zero **K1-wrong, eligible-alternative-correct** opportunities in 19 independent roots gives \(1-.05^{1/19}=14.59\%\) as the one-sided 95% upper bound on the best achievable selection gain. Stop that menu. Otherwise test one frozen zero-query selector on 96 fresh independent primary roots plus controls. Require ≥15 pp paired gain, exact one-sided \(p<.05\), zero new control failures, no increase in wrong admissions, warm end-to-end p95 ≤2,500 ms, ≤3,584 MiB and zero retained. Correct alternatives missed by selection identify a different residual from unanimous wrong menus. Even recovering all four old confirm errors gives \(p=1/16\); those roots are regression evidence. |
| **X-42** | One bounded relation and one backdated correction. Compare independently typed and raw observations on identical cases, including swap, restore and irrelevant edits. Equalize `question_date`, ≤4 KiB visible read, ≤32 KiB durable state and answer/action interface against a date-aware append-only bitemporal KV journal. Require 100% finite historical/current/no-future and intervention controls, ≥5 pp paired gain at \(p<.05\) on each claimed native endpoint, and the registered read-time condition. A journal tie retains the journal. Failure of raw extraction redirects the extractor; failure with a correct typed input redirects frame, rule or action. Bring the already-repaired static KB semantics through temporal parity. |
| **X-43, conditional** | After the ordered gates, open only for a reproducible post-X-41 1.5B residual with adequate inputs, an expressive bounded frame and an independently checkable target. Compare direct-student RLOO to strongest matched refreshed SFT+contrastive, including verifier-selected supervised examples. Match initialization, families, replay, verifier calls, train budget and Q8 deployment. Require ≥5 pp paired gain at \(p<.05\), ≤1 pp loss per legacy stratum, zero new control failures, no increase in wrong admissions, Blade fit and release. A 16-item stratum permits zero net losses. A supervised tie or excess forgetting ends promotion. No-replay alone cannot falsify the replaying treatment. A 7B teacher requires separate train-side oracle headroom. |

The charter and PI review give the source definitions for these gates. In particular, source/frame insufficiency closes the corresponding training residual. It is not a reason to train harder. [Decision charter](/home/kmosoti/Projects/labs/violet/experiments/X-40/decision-charter.md:9) · [PI settlement rules](/home/kmosoti/Projects/labs/violet/experiments/X-40/astra-review.md:17)

**Minimum instrumentation before crediting results.**

- **Separate terminal states all the way to the metric.** Record exact equivalent ground, strict refinement, strict relaxation, incomparable, correct canonical empty control, wrong or noncanonical control, groundable abstention, malformed, source rejection, non-vacuity rejection, solver unknown, disagreement, transport error and timeout. Keep operational rejection distinct from demonstrating a contradiction. Current pooled paths can remap or suppress solver errors, and the control grader can credit a syntax-valid nonadmission without establishing the requested canonical control. Explicitly test those cases. [Admission error paths](/home/kmosoti/Projects/labs/violet/crates/leonardo-lexical/src/admission/pooled.rs:75) · [Control grading](/home/kmosoti/Projects/labs/violet/crates/leonardo-lexical/src/x41/eval.rs:79)
- **Enforce actual menu eligibility.** Timestamp each draft and the complete warm path, meter subprocess work and retries, record per-direction outcomes and replay disagreements, and remove expired drafts from the recoverability oracle. The pooled solver’s query timeout does not bound a blocked transport read. A whole-arm deadline flag does not establish that every draft used in the diagnostic was eligible. Freeze both branches and fallback before any dialogic answer; keep assisted, random-question and zero-query denominators separate. [Pooled solver I/O](/home/kmosoti/Projects/labs/violet/crates/leonardo-verify/src/z3_pool.rs:123) · [Recoverability diagnostic](/home/kmosoti/Projects/labs/violet/crates/leonardo-lexical/src/x41/diagnostics.rs:128)
- **Measure the evidence path.** Log source and observation IDs, authority, valid and transaction intervals for assertions and links, version read, retrieved bytes, durable bytes and commit result. Compare incremental, restart, duplicate and full-recompute answers at identical snapshot cuts. Include withdrawal of one of two independent supports, last-support withdrawal, empty foundation, absent group and a backdated link. Keep a fresh independently authored semantic reference outside the candidate.
- **Keep the reward baseline exact.** X-40’s shaped reward gives a conjunction −.25 against −.2667 for guessing an intended rule in its three-way example, and ranks vacuity −.80 above incomparability −.90. Start X-43 with exact equivalence or the correct canonical control as success. Freeze all other terminal dispositions before training. Equal rewards within a group give zero RLOO advantage. [Reward counterexample](/home/kmosoti/Projects/labs/violet/experiments/X-40/astra-review.md:76)

### Exact ledger recommendation

The following are **proposed additions**, in order, to the ledger array. X-41’s proposed `in_progress` represents the operator report and public implementation commits. The current sealed ledger contains none of these four rows. Register X-41–X-43 with matching review cards. Keep the fourth row in the captured protocol as a reservation until its opening decision can be recorded. `waiting` is visible in the KB frontier and the schema has no `reserved` or `cancelled` state.

```json
[
  {
    "study": "X-41", "prerequisites": ["X-40"], "owner": "Sol", "model": "gpt-6.2-sol",
    "state": "in_progress", "work_window": "Single Blade worker, 0 CU",
    "acceptance": "Frozen three-draft selector versus x39-15b-full-k1. Prespecified 19-root opportunity screen; 96 fresh independent primary roots if open. Gain >=15 pp, exact one-sided p<0.05, zero new control failures, no increase in wrong admissions, warm end-to-end p95 <=2500 ms, kernel dmem <=3584 MiB and zero retained VRAM.",
    "evidence": ["experiments/X-40/decision-charter.md", "experiments/X-40/astra-review.md"],
    "next_action": "Complete Phase 1 eligible-menu and terminal-accounting checks. Freeze the zero-query selector and record the screen disposition before any independent confirmation."
  },
  {
    "study": "X-42", "prerequisites": ["X-41"], "owner": "Sol", "model": "gpt-6.2-sol",
    "state": "waiting", "work_window": "Single worker after X-41 disposition",
    "acceptance": "Version assertions and support memberships on valid and transaction time. Match question_date, <=4096 visible read bytes and <=32768 durable bytes against the date-aware bitemporal KV journal. All finite intervention and historical controls correct, incremental/restart/recompute parity, >=5 pp paired gain at p<0.05 per claimed native endpoint, registered read deadline.",
    "evidence": ["experiments/X-40/decision-charter.md", "experiments/X-40/astra-review.md"],
    "next_action": "After the ordered gate disposition, bind the static support repair to the temporal evaluator, freeze the matched journal and independently authored observations, then score raw and typed paths separately."
  },
  {
    "study": "X-43", "prerequisites": ["X-42"], "owner": "Sol", "model": "gpt-6.2-sol",
    "state": "waiting", "work_window": "Conditional bounded Split::Train Colab allocation and single-worker Blade evaluation",
    "acceptance": "For an eligible grounded residual, same-initialization 1.5B direct RLOO versus strongest matched refreshed SFT plus contrastive. Gain >=5 pp at p<0.05, prior-stratum loss <=1 pp, zero new control failures, no increase in wrong admissions, matched Q8_0 Blade deployment with <=3584 MiB and zero retained VRAM.",
    "evidence": ["experiments/X-40/decision-charter.md", "experiments/X-40/astra-review.md"],
    "next_action": "Record the residual, evidence sufficiency, frame expressivity and independent target first. Record a dated conditional no-run if these fail. If opened, freeze reward terminals and matched budgets, use Train only and verify Active assignments: 0."
  },
  {
    "study": "X-44", "prerequisites": ["X-43"], "owner": "Sol", "model": "gpt-6.2-sol",
    "state": "waiting", "work_window": "Reserved post-X-43 single-worker continual-world comparison",
    "acceptance": "Open only under the post-X-43 trigger in the orthogonal PI protocol. Compare prequential variants A-G to the frozen matched retrieval or symbolic incumbent. Require the registered paired benefit, retention, integrity, deadline, memory and release gates. Record infeasible and inconclusive arms explicitly.",
    "evidence": ["experiments/X-40/decision-charter.md", "experiments/X-40/orthogonal-substrate-pi.md"],
    "next_action": "Register only after documented prior gate dispositions, a positive mechanism-specific trigger, independent custody, and frozen world, budget and scoring manifests. Otherwise retain the incumbent and leave the reservation unopened."
  }
]
```

For each registered study, the companion `review.experiments[]` wrapper is `{experiment, origin, sources}`. The nested fields are `id, family, question, baseline, treatment, controls, metrics, decision_gate, falsifier, device, dependencies, priority, phase, status`, all strings. Match ledger prerequisite order exactly using semicolon-separated `dependencies`. Use the existing X-40 charter as the origin for Gates 1–3 and the captured PI protocol for the X-44 reservation. Reference existing registered source IDs. A terminal ledger row needs a nonempty `outcome` and actual readable evidence paths. A source URL must resolve to its real local file or supported external source.

The frontier treats `complete` and `pilot_verified` as satisfied prerequisites. `not_promoted` and `inconclusive` do not automatically satisfy them. Where the charter permits the next, scientifically independent gate after an unsuccessful predecessor, record the disposition and a specific live `waives_prerequisite` lineage from dependent study to prerequisite. The same applies to a genuinely closed conditional X-43 branch. A pending gate, absent study card, or unused queue slot confers no waiver. [Frontier semantics](/home/kmosoti/Projects/labs/violet/knowledge/schema.sql:1124)

### X-44 opening rule, variants and settlement

The numerical choices in this subsection are **new PI proposals** for preregistration. They carry no X-40 policy authority until adopted.

**Opening rule.** Require recorded X-41 and X-42 dispositions and an executed or explicitly closed X-43 branch. Require an independently observable target and a custody-clean simulator. Then require at least one of the following mechanism-specific triggers, reproduced on **two disjoint public `Train` panels of 32 independent roots**, with at least four affected roots per panel.

1. A grounded rewrite or composition error survives **both** X-41 selection and executed direct X-43 optimization. An independently checked corrective answer exists under the same visible frame. A skipped X-43 cannot satisfy this branch.
2. A bitemporal capacity failure survives competent X-42 journal and graph implementations. A public diagnostic changing only the read/state cap repairs the same affected roots. A missing date, missing observation, or broken support link fails this trigger.
3. After the symbolic gates pass, a separately recorded decision reopens perceptual `LoweringBinding`. On the same independently labeled worlds, privileged observations rescue decisions that the raw extraction path misses. This opens the perceptual donor comparison only.

A charter trigger opens an experiment, not a deployment. Arbitrary topology evolution needs an additional diagnosed failure of bounded module composition. Heavy belief revision needs a contradiction that authority ordering and temporal intervals genuinely leave unresolved.

**World and custody.** Generate executable worlds with dated facts, a backdated correction, independent supports, withdrawals, irrelevant edits, restoration, novel compositions, conflicting reports and a source with insufficient authority. Commit each prediction before revealing its outcome. Record generation, observation, admission and derived prediction as different event types. Fix a common sequence of authorized public support events and make time-indexed snapshots after each prefix. Any neural adaptation consumes only designated `Split::Train` support. Terra scores fresh hidden queries against frozen snapshots, with no held-out labels returned to the learner. Report public prequential adaptation and blinded frozen-snapshot transfer as separate endpoints. This design tests adaptation to the authorized stream; learning online from a novel private stream would require a different, explicitly approved custody contract.

| Variant | Treatment | Discriminating comparison |
|---|---|---|
| A | Frozen X-39-class proposer with static state | Establish prior knowledge, deadlines and intrinsic control behavior. |
| B | Same proposer plus competent date-aware retrieval over authorized history | Establish how much event access alone repairs. Include a tuned query and date filter. |
| C | Same proposer plus bounded fast neural memory | Compare against B and a matched reset/sham update. Count momentum, gradients and writable state. Start with TTT-linear if the diagnosed residual is associative. |
| D | Same proposer plus mutable typed journal/support | Compare to B with identical evidence and caps. Run gate-on/off in a separately scored shadow replay of the **same proposals** to identify admission’s contribution. |
| E | Continually adapting action-conditioned predictor | Compare frozen versus adapting encoder/predictor, with migration, anchor and semantic-probe checks. Applicable to the perceptual or predictive trigger. |
| F | Neuro-symbolic recurrent or diffusion proposal and revision | Match total passes, proposals, verifier calls and time to repeat/search controls. Generated trajectories have proposal provenance. |
| G | Complete proposed fusion | Run only if it fits and constituent mechanisms have a relevant residual. Compare with the strongest simpler arm and remove the nominated contributing component. A–G alone are not a factorial identification of interactions. |

**Budgets and endpoints.** Freeze the stronger of B and D on public training diagnostics as the incumbent. For the ordinary tier, retain 4 KiB visible read and 32 KiB mutable durable state per world. For a verified capacity trigger, preregister a separate matched tier of 8 KiB and 64 KiB for **all** arms. Count indices, fast-weight deltas, optimizer state retained across events, caches and replay buffers against their applicable budgets. Account for immutable model weights and transient workspaces separately. Give every arm the same information, answer time, query allowance and worker envelope. An arm unable to implement the declared budget is `infeasible` for that tier.

Use **256 independent world roots** for the proposed primary comparison, with all questions, paraphrases, time points and interventions nested under their root. Freeze one binary primary outcome per root: correct post-correction action **and** correct preserved historical answer, with all required integrity controls passing. Also report acquisition delay, prior retention, novel composition/transfer, false permission, false exclusion, unsupported admission, correct abstention, read/write bytes, energy or time where metered, p50/p95, peak RAM/device bytes and release. An always-abstaining system fails the groundable endpoint.

For a full panel, preregister six contrasts: B–A, D–B and C/E/F/G against the public-selected incumbent. For a paired contrast, estimate \(\Delta=(W-L)/256\). A conservative simultaneous interval is available without treating nested questions as independent: form two-sided Clopper–Pearson intervals for the 12 marginal win/loss probabilities at coverage \(1-.05/12\), then use \([L_W-U_L,U_W-L_L]\) for each difference. Freeze applicable contrasts before scoring; retain the full multiplicity allowance for a subset.

- **Promote a donor** only for ≥5 pp observed primary gain with simultaneous lower bound above zero, zero new integrity/control failures, ≤1 pp observed loss per prior stratum, warm p95 ≤2,500 ms, current-boot X-00 qualification, ≤3,584 MiB device memory, zero swap and zero retained VRAM. G must also beat its strongest simpler eligible comparator under a frozen comparison with multiplicity accounted for.
- **Retain the cheaper incumbent** when the simultaneous upper bound on donor gain is below +5 pp and the incumbent meets integrity and retention requirements. An interval spanning consequential gain and zero yields `inconclusive`. A nonsignificant superiority test by itself cannot establish equivalence.
- **Stop or redirect** on a replayable unsupported write, future-information leak, stale-coordinate use after migration, private-label exposure, uncontrolled source mismatch, or resource breach. Preserve the failing trace and score its terminal state. A raw-observation failure rescued by the typed oracle belongs to lowering; a typed-oracle failure belongs to rule/frame/action. Neither earns a memory promotion.

Implementation remains pure Rust 1.100.0, edition 2024, `#![forbid(unsafe_code)]`, ≤350 LOC per `.rs` file checked by `xtask verify-boundaries`. Sol leads the single execution queue, Luna owns public specifications and fixtures, and Terra independently owns holdout, scoring and replay. Local qualification uses 0 CU. Any subsequently authorized heavy training stays on bounded `Split::Train`, with verified `Active assignments: 0` at teardown. Freeze candidate output before grading and bind the receipt to Git, input, evaluator, model, encoder, policy, hardware and snapshot identities.

### What settles the three hypotheses

| Hypothesis | Evidence that would support it | Outcome that changes the decision |
|---|---|---|
| **H1 — admission and provenance** | On identical proposals and source histories, source-bound admission closes independently verified false permissions or incorrect historical revisions while retaining correct coverage. Frozen replay identifies the responsible check. | A competent cheaper journal/retriever matches the integrity, correction and coverage endpoints at lower cost, or the kernel accepts a replayable false result inside its claimed frame. The first narrows architectural necessity. The second invalidates the specific assurance claim. |
| **H2 — premature fusion** | B or D meets requirements and the simultaneous upper bound excludes a +5 pp donor gain, or the donor cannot fit the matched resource tier. | A trigger-specific C, E or F wins on fresh independent roots within all gates, and a matched reset/removal removes the gain. Adopt that mechanism. G requires its own incremental result. |
| **H3 — epistemic slippage** | A bound source swap, stale encoder, imagined observation, or unsupported high-utility event changes an accepted answer incorrectly; hard admission, migration, or source intervention removes the error on the same case. | Passing independent interventions bounds the observed risk for that revision and cohort. It cannot overturn the rotation proof or establish that surprise implies truth. Failure under privileged correct observations redirects the diagnosis to the formal frame or action interface. |

**Provenance and verification boundary.** The sealed ledger SHA-256 is `ab1ca7a9174f30dd951e42332b67d24f394dff43a5dc2e1896d914c895cbd132`, the charter is `4a0332eb2d7553be9119ecc36e83f177feeec57ac08b9d344a659691fa4fbde7`, and the manifest is `fe54c24bdd297cce90278087b8bcd5980977a502b3a623d7040028c46e334ee2`. The relevant shard digests are `5455e518bb09c57cd232a89e55ff35a04ebf08bc5518feda369f1f103c623339` for `wave5_x40`, `511dbd2182ce5a2739a1f50350ef293ec77eda96da141db75243f72a84aaaa20` for `wave5_kb_curation`, and `5dac7206759b52ccdf2a8d7f20884eb58d3a262b2a08203b96881aaec95e475d` for `wave4_x39`. The in-memory checks establish draft SQL compatibility. The captured response contains no new campaign receipt, full index rebuild, deployment qualification or X-41 promotion. **The present research decision is to finish the eligible-menu measurement on the frozen X-39 incumbent.**
