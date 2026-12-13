# Missing telemetry and causal claims

The deterministic replay covered 1,134 cases from 162 released transition-world groups. Each group was tested under seven delivery schedules, including reordered records, missing records, and late or missing corrections. The truth is the visible outcome of one known command inside the simulator. [Frozen protocol](protocol.md)

| Method | Natural claims | Natural false claims | Matched claims | Matched false claims |
| --- | ---: | ---: | ---: | ---: |
| Delivery-order attribution | 972 | 444 | 486 | 222 |
| Sequence and revision attribution | 912 | 162 | 486 | 0 |
| Scoped completeness | 486 | 0 | 486 | 0 |

The scoped method covered 42.9% of cases. At that coverage, delivery-order attribution made 102 false change claims, 60 false no-change claims, and 60 wrong-command attributions. The indexed control had no errors once the same count was selected by its preregistered evidence rank. This study therefore did not meet the promotion criterion of fewer errors than both controls at matched coverage. Scoped completeness enforced abstention directly when required evidence was absent. These observations are limited to the synthetic scopes and injected faults. [Full scores and selections](runs/causal-loss-v1/report.json)

The scoped query took 1.19 ms median for the full fixed workload and used 1,160 bytes of incremental traced Python heap. The corresponding medians were 0.66 ms for delivery order and 0.62 ms for indexed attribution. The complete worker peaked at 28,971,008 bytes of host memory. The query timings exclude trace construction, scoring and I/O. [Timing samples](runs/causal-loss-v1/performance.json) · [Worker receipt](runs/causal-loss-v1/worker.json)

The independent checker replayed the selected simulator traces, verified every outcome and matched selection, and rejected an injected assertion in a scope that should remain unknown. Two complete exports produced the same scores and decisions byte for byte. [Verification](runs/causal-loss-v1/verification.log) · [Per-case decisions](runs/causal-loss-v1/decisions.jsonl)

From the project directory, replay using the released evaluator and a fresh output directory.

```bash
out=$(mktemp -d /data/tmp/violet-missing-telemetry.XXXXXXXX)
evaluator=/data/violet/corpora/capacity-matched-v1/first/evaluator.jsonl
sha256sum -c experiments/X-10/runs/causal-loss-v1/inputs.sha256
./workflow/run-cpu --receipt "$out/worker.json" -- \
    python3 -B experiments/X-10/study.py "$evaluator" "$out/result"
./workflow/run-cpu -- python3 -B experiments/X-10/check.py "$evaluator" "$out/result"
cmp "$out/result/report.json" experiments/X-10/runs/causal-loss-v1/report.json
cmp "$out/result/decisions.jsonl" experiments/X-10/runs/causal-loss-v1/decisions.jsonl
```
