# X-30 sealed world-state corrections

The typed index and the matched guarded journal scan answered all 32 correction pairs correctly under the same 4 KiB evidence and output limits. They matched the independent oracle on initial answers, corrected answers, evidence-removal answers, provenance at each step, rejected events, and fresh-process reconstruction. The observed paired gain was zero. The run therefore supplies no correction-accuracy basis to prefer the index. It did not measure index and scan latency or larger-journal behavior.

| Arm | Corrected answer | Corrected provenance | Rejection | Fresh-process reconstruction |
|---|---:|---:|---:|---:|
| Typed index | 32/32 | 32/32 | 32/32 | 32/32 |
| Matched guarded journal scan | 32/32 | 32/32 | 32/32 | 32/32 |
| Historical X-29 adapter | 24/32 | 20/32 | 28/32 | 32/32 |

All three arms scored 32/32 on initial and removed-evidence answers and provenance. The historical adapter is descriptive because its chronology, conflict, and independent-review fields differ from the two matched arms. Its lower score cannot isolate a benefit from indexing or type representation. The two primary arms share event validation and output semantics and test retrieval through different storage representations.

The SQLite integration proof exercised source-window commits, initially unverified proposals, independent corrections, duplicate and conflicting retries, timestamp ordering, an invalid verifier, bounded views, and byte-exact replay after a fresh process. It detected a modified content object and a missing terminal event.

## Reproducibility

The sealed candidate process ran offline with only the candidate projection mounted. The grader received the separately held keys after predictions were frozen. The lifecycle charged one second for the complete 32-pair command, including process startup and sealing. The launcher admitted four physical CPU cores. That duration measures the invocation and does not compare the two arms.

| Record | Identifier |
|---|---|
| Candidate source content revision | `3cdc5c4ca9bcf93e497c4aecc0982ce804b1742a` |
| Candidate runner SHA-256 | `115e1b8890e6b46b59761b7492bc6d37f68e11af94e3374a18e3d7339e2322a2` |
| Built Violet world SHA-256 | `99bcf2e499d741b81616a5e49dc3880e95386db27dd0f1fbf4b6b857a8699e33` |
| Built historical X-29 reference SHA-256 | `afdf5de47a597f11577e013df02858e573e67662ee6609550a43e09758556aec` |
| Candidate projection SHA-256 | `68a1a54504647dfea1a8c26d1e0a2dd94983f84e5322a5057f58f4f541dafda8` |
| Frozen predictions SHA-256 | `64ee859ff5f3528c21c38be089edfcf61e927293689ef039c2f43194cb7ccdbd` |
| Independent grade SHA-256 | `4b9c5408308280ff2044a18032437ee50d2627d11c700b4dd6e8e9ea24804785` |
| Candidate and host proof runs | `state-paired-sealed-01` and `state-host-proof-01` |
