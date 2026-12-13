# Check a Rust operator with public examples

This one-case engineering example binds the native Qwen and Open-dCoder
adapters to the coordinator. With `every_case`, it checks each distinct
proposed operator, including an agreed choice. The fixed case leaves a gap in
`fn add(left: i32, right: i32) -> i32` and offers `+` and `-`.

The separately bound evaluator validates the request against its own template.
It inserts only an offered operator, compiles the result with Rust 1.100.0, and
executes the three public examples `(7, 2) → 9`, `(-3, 8) → 5`, and
`(10, -4) → 6`. An assertion panic yields a failing verdict. Toolchain,
launch and other evaluator errors abort the run. The inference requests
contain the source and offered operators.

From the repository root, with the installed CPU runtime, native checkpoints,
and Rust 1.100.0 available, run the example into a fresh local directory.

```bash
example=experiments/composite/operator-critic/example
runtime=/data/violet/public-models/inference-cpu-01/si-runtime/violet-modules
run=$(mktemp -d)
flock /data/violet/public-models/module-survey-01/cpu.lock \
  workflow/run-cpu --receipt "$run/worker.json" -- timeout --kill-after=5 240 \
  "$runtime" coordinate "$example/plan.json" "$example/cases.jsonl" "$run/attempt"
cat "$run/attempt/decisions.jsonl" "$run/attempt/evidence/verdicts.jsonl"
```
