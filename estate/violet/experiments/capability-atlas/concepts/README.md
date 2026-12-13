# Research concept coverage beyond the released bundles

This index separates proposal families in the post-autoregressive roadmap from
X-26's 14 imported bundles. A paper or runnable control does not imply an
available trained checkpoint. Each row records current evidence, provenance,
and the next measurement that could change priority. The table uses the frozen
inventory at Violet base `07d5a41a`. The [trained Text8 Edit Flow study](../editflow/README.md)
and the [matched Luna Low XSum run](../provider/result.md) extend that inventory
in separate experiments.

| Concept | Current status and evidence | Weights / provenance | Decision-changing next measurement |
|---|---|---|---|
| Discrete flow matching | The native flow control exactly enumerated a two-bit masked process for three joint laws and five schedules; it uses oracle posteriors, not a learned denoiser. Endpoint TV decreased from 0.350 / 0.413 at one step to 0.005469 / 0.006453 at 64 steps for correlated laws. [Prior method and result](../../intelligence-modules/other/README.md#discrete-flow-matching) | No flow-trained weights are cataloged. Paper: [Discrete Flow Matching](https://arxiv.org/abs/2407.15595). | The frozen three-bit exact screen tests whether three-way dependence follows the same step/fidelity pattern. A later capability test needs the same typed-edit data, tokenization, parameter/training budgets and exact functional grader for masked and AR controls. [Protocol](dfm-three-bit-protocol.md) · [Result](dfm-three-bit-result.md) |
| Codec / learned discrete representation | The NCM XSum codec distinguished all six Rust expressions by code, but reconstructed zero exact expressions or registered behaviors at all nine levels. GPT-2 byte BPE round-tripped all six. [Codec result](../../intelligence-modules/codec/result.md) | NCM XSum tokenizer/generator are released weights (catalog pin `d342ce8…`, implementation `c702742…`); no program-behavior codec weights exist. GPT-2 tokenizer pin is `607a30d…`. | Fit codebooks on training families only; report rate-distortion, exact and behavioral reconstruction, collisions and held-out functional completion against byte/token controls. Charge fit, decode and verification cost. |
| Latent workspace and world model | CODI scored 7/16 GSM8K with feedback versus 3/16 with feedback zeroed. Coconut scored 16/16 in both native and zero-feedback PrOntoQA runs. LeWM beat persistence and shuffled actions on next-embedding loss for 16 clips, but own-target retrieval was 2/16 with ties allowed. Separately, X-03 planning put the action-conditioned latent planner 13.05 points behind a lookup-table control on 697 held-out tasks. These distinct tasks do not establish a general latent-workspace capability. [Latent results](../../intelligence-modules/latents/results.json) · [X-03](../../model-comparisons/README.md) | CODI, Coconut and LeWM are released catalog entries; no new weights are proposed here. | Keep the table planner as incumbent. Reopen planning on preregistered partial-observation or long-context transfer where table state is insufficient; compare goal success and exact-oracle violations under matched search/compute. Expand latent-reasoning holdouts and keep native feedback ablations distinct. |
| Typed repair and non-AR editing | In the 123-case, five-seed X-04 study, grammar led masked editing by 12.43 percentage points in behavioral success (13.34 at the 1 ms deadline). On reused X-23 cases, grammar plus learned ranking found 28/32 first fixes; Open-dCoder found 14/32 and Luna Low 5/32. [Control qualifications](../../intelligence-modules/other/README.md#prior-standalone-results-and-control-qualifications) | Open-dCoder-0.5B is pinned at `d0d86d5…`; Qwen at `ea3f247…`. Grammar, AST/typed operators and the exact evaluator are deterministic controls, not neural weights. | Retain grammar. A fresh comparison needs a development-defined class grammar cannot express, held-out tasks, one exact functional verifier and proposal-plus-validation latency. Make public checkpoint or training provenance explicit for any flow/typed denoiser. |
| Planning control / CRAM-inspired symbolic energy | CRAM preferred supplied valid candidates on 16/16 pairs each for Sudoku, graph coloring and Maze-Unique. BFS matched 256/256 reachability queries. The larger X-03 result favored the lookup table over latent planning. Candidate ranking and goal-directed planning remain distinct claims. [X-26 findings](../../intelligence-modules/README.md#what-the-native-comparisons-suggest) · [X-15 replay](../../campaign-verification/x15-development-score-replay.md) | CRAM weights are public catalog entries (`62bbe83…`). BFS/table dynamics are exact symbolic controls without learned weights. CRAM's maze is Maze-Unique, not EBR's Maze-Hard. | For a learned ranker, freeze shared candidate trajectories with high-reward infeasible examples, exact transition checks and environment shift. Compare against cheap feasibility rules and table/BFS under the same candidate/verifier-call budget. |
| Typed repair/evidence coordination | The typed interchange replayed 644 replies across 36 interfaces. The coordinator routed Qwen and Open-dCoder through one Rust question; exact evaluation was needed because both shared wrong answers twice. Synthetic admission tests do not establish real authorization. [Interoperability](../../intelligence-modules/interoperability.json) · [Coordinator study](../../composite/operator-critic/decision.md) | Coordinator, typed contracts and exact evaluator are deterministic software controls. Qwen/Open-dCoder are pinned public weights. Luna is an external service, not a local checkpoint. | Keep an independent exact evaluator on disputed candidates, preserve unknown/abstain, and measure accepted correct fixes and evaluator cost against grammar alone on fresh cases. Model agreement is not proof. |
| NeuroDyna / self-modifying model | No NeuroDyna or self-modifying architecture, bundle, implementation, experiment card or result appears in the checked-in catalog at base `07d5a41a`. The nearest proposal is X-08 developmental replay with frozen/FIFO controls; it concerns memory updates, not self-modifying code or weights. | No public/pinned weights identified. None are used. | Keep unscoped pending a concrete paper/repository, checkpoint identity and target behavior. If pursued, isolate versioned updates, immutable parent weights, held-out retention/transfer, byte-identical rollback and prohibit promotion from operational anomaly alone. |

The three-bit exact follow-up confirms finite-step bias on two correlated oracle
laws and zero error on the independent law. It is an analytical qualification,
not a model result. See [protocol](dfm-three-bit-protocol.md) and [result](dfm-three-bit-result.md).

## Provider disposition: GPT-6 Luna Low

Luna Low is an authenticated provider comparison, not part of the released
bundle inventory or an offline candidate. On the reused 32-case X-23 Rust
development panel it scored 5/32 first fixes; grammar with learned ranking
scored 28/32. On 16 public XSum articles, ROUGE-L F1×100 was 27.01 and strict
support for the visible prefix was 10/16; the lead sentence was supported on
16/16 and NCM on 1/16. These task-specific outcomes do not support a general
provider ranking. The concept audit reused these historical records. [X-23 provider evidence](../../composite/runs/development-20261119/README.md) · [XSum audit](../../intelligence-modules/evaluation/README.md)

## Interpretation boundaries

The public checkpoint inventory is evidence about released weights and their
native tasks. The exact flow screen is an algorithmic control. The roadmap is a
proposal. Synthetic exact controls can qualify equations and evaluators; they
cannot establish neural generalization, benchmark utility or laptop
performance of an untrained model.
