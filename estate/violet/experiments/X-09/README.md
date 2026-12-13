# Scoped verification

This study produces four versioned assurance verdicts for the [released transition worlds](../X-02/README.md#benchmark-release). The Rust runner classifies each verdict from the evidence it computed. The independent verifier reconstructs the expected report from the digest-pinned evaluator and reruns the rejection checks. [Frozen protocol](fixtures/protocol.md)

| Verdict | Evidence |
| --- | --- |
| Proved | All 216 one-step reservoir transitions preserve valid states at capacities 3, 5, and 7 under the regular and shifted rules. |
| Refuted | A shifted reservoir `take` at capacity 3 moved from level 2 to level 0 with direction 0. The report binds the witness to its evaluator group and step. |
| Tested | The first six of 54 long-horizon rotor groups agreed with the reference. The sample included 18 distinct traces and 144 transitions. |
| Unknown | The published evaluator has no rotor observations at capacity 9. |

The independent check rejected promoting Tested or Unknown to Proved, changing the counterexample, and replacing a boolean scope value with an integer. [Report](runs/scoped-verdicts-v1/report.json) · [Verification](runs/scoped-verdicts-v1/verification.log) · [Worker receipt](runs/scoped-verdicts-v1/worker.json)

From the project directory, use a fresh output location and the evaluator from the released corpus.

```bash
out=$(mktemp -d /data/tmp/violet-scoped-verification.XXXXXXXX)
evaluator=/data/violet/corpora/capacity-matched-v1/first/evaluator.jsonl
sha256sum -c experiments/X-09/runs/scoped-verdicts-v1/inputs.sha256
./workflow/run-cpu --receipt "$out/worker.json" -- \
    experiments/X-09/run-study "$evaluator" "$out/result"
cmp "$out/result/report.json" experiments/X-09/runs/scoped-verdicts-v1/report.json
```
