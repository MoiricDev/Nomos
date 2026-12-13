# MultiPL-E Rust adapter conformance, November 18, 2026

Violet and the pinned upstream Rust evaluator agreed on all 16 controls across the four [frozen HumanEval Rust tasks](../multipl-e/selection.json). Both executed the exact original Rust assertions appended to the chosen control bodies with Rust `1.100.0 (0ef1bc386 2026-11-09)`. The run used the local Fedora CPU worker and a network namespace without external access.

| Original task ID | Correct | Compiling wrong | Invalid type | Runtime deadline |
| --- | --- | --- | --- | --- |
| 1, separate parentheses groups | Pass | Assertion failure | Compile error | Timeout |
| 2, truncate number | Pass | Assertion failure | Compile error | Timeout |
| 3, below zero | Pass | Assertion failure | Compile error | Timeout |
| 4, mean absolute deviation | Pass | Assertion failure | Compile error | Timeout |

The published Rust split contains 156 distinct original IDs. The first pilot used ID 0, leaving 155 eligible before selecting IDs 1–4 in numeric order. The upstream comparison ran the unmodified `eval_script` at commit `3025a531af7450e7df8b96fe0440e9804480bbad`, with a 15-second compiler deadline and a five-second runtime deadline. The reported timeout cases reached execution. The artifact check confirmed compile error E0308 in both implementations and assertion panic messages in every wrong-answer case. The worker completed in 41.687566 seconds with peak cgroup memory of 80,068,608 bytes, under the 16,000,000,000-byte cap with no swap or OOM events.

This is adapter conformance on four tasks and four outcomes. Compile deadlines, other tasks, and model pass@1 remain unmeasured.

| Archived artifact | SHA-256 |
| --- | --- |
| MultiPL-E Rust Parquet | `92dba15e4da4deb4dbae5e15ce1712c95ec5a63c3ead69886271470309d9d314` |
| Frozen selection manifest | `58285d9bb44da9d6e16a0fc9207cab1da5af874c32c506c909cbec6f6457d758` |
| Pinned Violet source tree listing | `0f19381e02752ce62f1b4ffe8a287b50b82ec40fffa66883e2dd6382496bba89` |
| Upstream `eval_rust.py` | `c75ea5cdab9c32724abe97a1cc848000c3c53280cdc07192e2e04b37d08623cf` |
| Upstream `generic_eval.py` | `5066edd53e80f8a4dc005f207ee20523e482ebc3211492d27d52c669641cdb83` |
| Worker receipt | `3e56577ee08ca80f0e9acbace2d8ddee98443837de8a1b82acab0b3a341ee83d` |
| Conformance log | `13732078c0b40f60372a1a449bea9877f528c083091833831fc438c2f78ae9e8` |
| Per-cell classifications and assembled program hashes | `f99b2e96e19de807fc875cdedbf7853e9caf7be5ee135bc94d45602daba64ccd` |

Violet execution revision `3d634f75a2ba6a2bfa2411621fd2c0fa212e408b`. Grader inputs, assembled programs, and logs remain under `/data/violet/x22-multi.Fr7hUTWz`.

FabricO11y confirmed local custody and query visibility for run `0a6fd58c-db0f-5a5a-99b1-844b2822cbc4`. Terra independently reconstructed and replayed all 16 controls. [Independent verification](x22-multipl-e-v1-independent.md)
