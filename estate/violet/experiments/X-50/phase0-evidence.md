# X-50 Phase 0 local evidence

The 64-turn V5 Blade rehearsal passed the 4,800 MiB free-device profile. The fixed Train shard has a fresh nine-reference custody receipt, including X-50’s independent confirmation cohort. The controls deadline is frozen at 1,843 ms. The registered 4.0× recurrence check failed at depth 2 in two runs. The [finite-horizon experiment](stability-experiment.md) measures the remaining depths and tests which changes affect a checked decision. The [launch protocol](launch-protocol.md) specifies paid training eligibility.

The [frozen V5 results](stability-result.md) give the measured recurrence, controls, and funding decision.

## Earlier Phase 0 snapshot

At the first rehearsal attempt the Blade X-00 probe recorded 5,650 MiB of free physical device memory at the start of the attempt. The full rehearsal requires 5,656 MiB. The stateful confirmation reference documented at `/data/violet/x48-staging/stateful_chat` is also missing.

| Gate | Executed evidence | Pending qualification |
| --- | --- | --- |
| P0.1 session and memory | A 64-turn CPU rehearsal using tiny weights completed without turn errors. Titans reached revision 8 and held 2,097,152 bytes. Logical KV growth was zero. A separate five-turn CPU smoke used the pinned v5 weights and checked both public verifier routes. | The 64-turn Blade run, live KV allocation measurements, and post-exit VRAM measurement require a fresh passing X-00 gate. |
| P0.2 verification and rendering | The nine Metron process tests passed. They cover equality, negation, disjunction, domain conflicts, checked receipt binding, and the isolated Rust verifier. The BARB process test checks submission, receipt, witness injection, plan freeze, fidelity, and publication order for both public fixtures. The synthetic KB lookup returned a revision-bound citation and Titans revision stayed zero. | The public diagnostic exposed gaps in prose explanation and candidate selection. |
| P0.3 train trajectories | Four training tests passed, covering gradient reach, hidden outcome and predecessor isolation, split and custody validation, and all 32 finite, spectral, and collapse checks on synthetic inputs. The public overlap probe found zero exact matches in its six reference groups. | A fresh all-reference custody receipt, trained checkpoint stability, and held-family results are still needed. |
| P0.4 controls and search | The pinned control manifest and evaluation code cover v5, no-JEPA Qwen Q4, matched k=1 search, k=32, and the four state controls. Candidate exports contain 32 Dev episodes, 22 diagnostic turns, and all 48 SansIO tasks. | Warm Blade calibration, the shared budget freeze, matched arm outputs, independent Dev and SansIO grades, and paired estimates are pending. |

## Public CPU diagnostic

Independent grading of the frozen v5-backed k=1 CPU session found **0 of 22 turns passed** across six scenarios. Seventeen turns escalated, three asked for clarification, and two used the verifier. The policy turn returned an UNSAT receipt and omitted the requested minimal conflict. The lock-order turn selected a rejected candidate and omitted the requested explanation and repair. The small CPU best-of-menu process test found the passing lock-order candidate. These are descriptive diagnostics with different compute envelopes and no matched control estimates.

The CPU diagnostic worker reported zero turns with runtime errors, a 3,633,352,704 byte cgroup host-memory peak, and zero cgroup swap. GPU measurements are pending. The diagnostic output and grading artifacts are under `/data/violet/x50-runs/verification/`.

| Artifact | SHA-256 |
| --- | --- |
| Public CPU diagnostic output | `72004ca7e82e7efc82c70f920eb08e7704b098cf92bea3c3b155ee62ff6ca92a` |
| Independent diagnostic rubric | `eccbc03e3f189b8811ce7d675ef99dc01aa9018eb7b73c27a0bec7fc66196d27` |
| Per-turn diagnostic grades | `357a742942fb9d0d113a210fda61740fc1b3421d5ead80025ccb8aa23203ea0f` |
| Public overlap probe | `cc787ae158fbe14370d84318b6519f4e5b903830a13392e0432f327142c3723d` |
| Fixed-domain synthetic 96-turn train shard | `35f95258ef85e9ac6586c8529f3918b8ce2ae2d5f05535c74cbf29c2b9ed3254` |

## Custody

The private Stateful Multi-Turn confirmation reference is absent from the staged path and the available archive metadata. ARC and HLE candidate material is present. The public probe covers exact candidate-side overlap, including ARC IDs and grids, and leaves grader-only grids, HLE canaries, held near-miss families, Custodian1024, and subsequence overlap pending. Custodian1024 remains sealed. The protocol specifies one seven-comparator Holm family for a future unsealing.

The typed recall tests exercise the exact constraint registry. A latent contribution needs the frozen wrong-episode substitutions and independent grades. The staged prose-transfer stratum exercises workspace carryover. Its free-form setup does not authorize a Titans write.

Phase 0 used 0 CU. T1/T2 preflight remains dependent on the Phase 0 receipts.
