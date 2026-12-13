# X-17 development handoff · Program representation

Can a representation learned from an execution view find behaviorally equivalent Rust expressions on unfamiliar AST families while keeping boundary-condition differences visible? This handoff defines the first development screen. The [research dossier](README.md) supplies the representation-learning rationale.

Use X-16's typed expression domain with arithmetic, comparisons, and conditional branches on two signed inputs. Evaluate each well-typed expression on all 81 ordered pairs in `[-4,4] × [-4,4]`. Check the reference interpreter against compiled Rust at the fixture boundaries. A complete output vector establishes behavioral equality within this finite domain. [Rust repair source](../../experiments/X-16/)

Build three views per base program. Use a normalized typed AST, an independently authored semantics-preserving rewrite or equivalent repair, and a partial execution trace sampled at fixed input positions. Keep all 81 outputs with the grader. Include AST pairs that agree at each visible input and differ at one withheld input, such as a `>` versus `>=` branch with unequal outputs at equality. Include syntactically distinct equivalent pairs and retain ambiguous traces.

Partition by normalized AST family and group identical complete behavior across the proposed splits. Keep each base expression with its rewrites and near misses. Reuse X-16's public fixtures for conformance. Generate fresh families and private graded vectors for any statistical comparison. Version canonicalization, trace sampling, semantic checks, and the public projection before fitting.

Compare canonical AST retrieval, a train-only AST reconstruction encoder, and a joint AST–trace prediction encoder at matched dimension, data, and training compute. Use full-vector retrieval as the grader ceiling. Measure semantic retrieval, false merges on one-witness near misses, transfer to unseen families, and embedding covariance and effective rank. Record latency, training cost, and memory through the offline worker.

Start with one CPU development seed and inspect ambiguity and baseline performance before preregistering confirmation. Retain the explicit controls if the predictive encoder offers no gain on unseen families or merges more independently checked near misses.
