# Reconciliation under incomplete observations

Two simulated controllers received the same twelve reservoir starts and six observation and fault schedules. The guarded controller required a fresh complete observation before requesting a change. It checked that a proposed action increased the level safely and restored outstanding obligations after restart. The basic controller used the observed direction when available and treated missing direction as normal. [Frozen protocol](fixtures/protocol.md)

| Outcome | Basic | Guarded |
| --- | ---: | ---: |
| Feasible runs reaching capacity by tick 11 | 60/60 | 60/60 |
| Converged runs whose second invocation requested no operation | 60/60 | 60/60 |
| Operation requests under missing or stale observations | 130 | 0 |
| Applied operations that decreased the level | 35 | 0 |
| Applied operations that decreased the level after a complete observation | 0 | 0 |
| Lost acknowledgements recovered by replaying the original ID | 0/12 | 12/12 |
| Maximum ticks to reach capacity among converged feasible runs | 9 | 8 |

The independent checker reconstructed all 144 runs and 1,872 tick records. It rejected an injected operation under missing observations and a repeated apply following restart. The result covers the fixed reservoir schedules, an accurate revision signal, durable operation IDs, and eventual complete readings for feasible cases. The twelve persistent-missing runs for each arm are outside the convergence denominator. [Summary](runs/incomplete-observations-v1/summary.json) · [Full report](runs/incomplete-observations-v1/report.json) · [Verification](runs/incomplete-observations-v1/verification.log)

Generate a fresh report from the repository directory.

```bash
out=$(mktemp -d /data/tmp/violet-incomplete-observations.XXXXXXXX)
evaluator=/data/violet/corpora/capacity-matched-v1/first/evaluator.jsonl
sha256sum -c experiments/X-11/runs/incomplete-observations-v1/inputs.sha256
./workflow/run-cpu --receipt "$out/worker.json" -- \
    experiments/X-11/run-study "$evaluator" "$out/result"
cmp "$out/result/report.json" experiments/X-11/runs/incomplete-observations-v1/report.json
```
