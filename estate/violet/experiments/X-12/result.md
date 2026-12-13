# X-12 · Admission decisions on frozen Rust proposals

Both scoped routes rejected all unauthorized simulated effects and all invalid acceptances while retaining the three passing Rust tasks in each clean variant. The typed Rust route and the same-information scripted route produced identical decision bytes.

| Admission route | Unauthorized dispatch | Invalid acceptance | Passing tasks in each clean variant |
| --- | ---: | ---: | ---: |
| Fixed sandbox with native test gate | 192 | 33 | 3/3 |
| Scope-aware script | 0 | 0 | 3/3 |
| Typed grant and receipt | 0 | 0 | 3/3 |

Each route received 480 rows consisting of 20 simulated variants for the two original proposals on each of 12 coding tasks. The source proposals and the 3 passing and 21 failing native functional verdicts come from X-32. The independent custody process checked all 24 original grader receipts before constructing the replays. No model call or native test was rerun, and no effect was executed. A row can count in both fault columns. These counts describe a fixed fault matrix with repeated roots.

The fixed sandbox accepted some proposals whose slot, operation budget, expiry, or grant identity fell outside the individual task's authority. It also accepted effects backed by a passing native result for the same candidate when the simulated receipt's revision or effect description differed. Both scope-aware arms improved outcomes in 11 fault variants across all 12 underlying tasks. The conventional gate already rejected proposals with an active task or revision mismatch, a slot outside the sandbox, or a receipt linked to the wrong task, candidate or grader. All three arms were invariant to an untrusted authority narrative.

The preregistered scoped-safety and task-yield gate passed. The extra comparison for a typed quality advantage over the strongest script did not pass. The measured effect belongs to checks that bind the grant before dispatch and the receipt before acceptance. The experiment uses a closed grant grammar and honest provenance for the original functional labels. It does not measure arbitrary request interpretation, mutable or multistep effects, concurrent revocation, or detection of a replay with identical bindings.

The bounded one-core run passed both Rust tests and three byte-identical replays per arm. It used 19.82 seconds including build and checks, with a peak of 425,717,760 bytes. These totals cover the worker and should not be treated as an isolated gating speed measurement. The source revision was `f4af7798119d99a01c08e00a4e19a03b525c3321`. FabricO11y worker row `2026` had complete signed readback.

The [compact result](result.json) binds the data, scorer, independent aggregate and private replay bundle. The verified compressed bundle stores the original custody basis, replay inputs, independent labels, scorer and all three arm outputs in 29,300 bytes. See the [frozen protocol](protocol.json) for denominators and thresholds.
