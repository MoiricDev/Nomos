# Native proposer and critic execution

Both released models evaluated all 37 public Rust operator gaps. Their proposals
agreed on 33 and differed on four. The four handoffs kept both operators in
proposer–critic order.

| Case | Qwen proposal | Open-dCoder proposal |
| --- | --- | --- |
| `Rust/72` | `+` | `-` |
| `Rust/124` | `==` | `!=` |
| `Rust/152` | `+` | `-` |
| `Rust/115` | `+` | `-` |

The live Qwen choices and two-logit records matched the archived X-24 bytes.
Both offered replacements shared one exact native token slot in each case.
Open-dCoder truncated 13 contexts to the frozen 256-token cap. On the first
case, the restricted projection agreed with the released shifted head within
`3.82e-6` logits. Replacing the suffix changed its bidirectional logits by up
to 3.193 and left the causal control logits exact.

On the bounded Fedora CPU worker, Qwen used 29.48 s of sandbox wall time and
Open-dCoder used 24.76 s, including each model's load. Open-dCoder's 37 primary
forwards took 18.72 s wall and 111.70 s process CPU. The full worker took 60.85 s
and peaked at 3,286,638,592 bytes, including checkpoint verification, diagnostic
forwards and output freezing. These intervals describe two sequential cold
starts on a single reused public panel.

The candidate revision is `832e91684e621284df9143bc8d1cb5a76be75e34`.
The isolated native evaluator separately measures executable correctness.
[Run recipe](models_run.md) · [Frozen protocol](../../composite/operator-critic/protocol.md)

Artifacts are retained in `/data/violet/public-models/inference-cpu-01/composition-models`
with the sibling worker receipt. The SHA-256 digests are

| Artifact | SHA-256 |
| --- | --- |
| `solver.jsonl` | `ae3d4995e00f84ace55116354cbd6c4734aa8d2133634dcc72bb83ccd9c5f808` |
| `identity.json` | `8e04a8c81606d5bf51660a628347e5a44dd3f16700b780848c6fe3ec6e1d7b76` |
| `composition-models.worker.json` | `ac4c1be7a779a54bb3537dffeb1d7004396ac69534c3414a67dfa738e9206fb0` |
