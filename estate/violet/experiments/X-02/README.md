# X-02 · Exact transition worlds

The capacity-matched benchmark release covers the reservoir, escrow, and rotor mechanisms. Independent checks replayed 864 exhaustive one-step transitions and 23,464 steps across 6,548 exported traces. Two full exports were byte-identical. The 621 normalized groups had zero cross-partition overlaps. [Release audit](runs/capacity-matched-v1/audit.json) · [Measured worker](runs/capacity-matched-v1/worker.json)

## Benchmark release

The development partitions (train and validation) and the matched holdout each contain 60 groups. Their group counts agree for every mechanism, public capacity, and two-action program. The groups keep tasks with the same public initial observation and canonical actions together, including when hidden starts give different future observations. The other partitions test new action combinations, novel object spellings, eight-action sequences, and rule changes with visible counterfactual witnesses.

Use train to fit models and validation to choose settings. Score the matched holdout and each challenge separately, averaging the cases within each group before averaging groups. The evaluator reads complete traces and gives the model only the permitted prefix and task inputs. It retains future observations, hidden state, group IDs, and partition labels. [Frozen release protocol](families/fixtures/release-protocol.md)

Generate a fresh copy from the repository root. The release command reruns the independent verifier and compares every output byte against a second generation.

```bash
out=$(mktemp -d /data/tmp/violet-transition-worlds.XXXXXXXX)
sha256sum -c experiments/X-02/runs/capacity-matched-v1/inputs.sha256
./workflow/run-cpu --receipt "$out/worker.json" -- \
    experiments/X-02/families/run-release "$out/corpus"
cmp "$out/corpus/first/audit.json" experiments/X-02/runs/capacity-matched-v1/audit.json
```

## Original latch pilot

The question is whether small, exact transition worlds can yield reproducible, nonleaky traces with graded difficulty. The binary world has a visible state bit and a hidden latch. `arm` sets the latch, `clear` clears it, and `pulse` flips visibility only when latched, then clears the latch. Each candidate observation is the visible bit. With visible 0, the armed and unarmed worlds present the same initial observation and diverge after one pulse.

The [frozen protocol](fixtures/protocol.md) specifies the full alphabet, exhaustive generator, equivalence rule, and split assignment. Its inputs include Luna’s [12 hand-derived transitions](fixtures/transitions.tsv) and two separately worked replays. The generator exhausts every program of one to three actions from all four states.

The [pilot run](runs/latch-v1/run.log) replayed all 156 traces and all 408 transitions exactly against the frozen fixture table. Two emissions were byte-identical. The audit found 16 equivalence groups across 39 programs and zero cross-split overlaps among groups or candidate payloads. The test suite also deliberately assigned two equivalent programs to different splits and verified rejection.

| Split | Evaluator traces | Distinct candidate payloads |
| --- | ---: | ---: |
| Train | 136 | 94 |
| Development | 8 | 4 |
| Test | 12 | 6 |

The evaluator export includes both state bits and split metadata. Candidate payloads contain the action sequence and visible observations, sorted and deduplicated. The one-family pilot remains an oracle and interface smoke test. [Source evaluation discipline](../../source/Post-AR%20Experiment%20Plan.md#5-data-generating-process-and-evaluation-discipline)

From the repository root, run the pilot under the CPU worker and verify the generated artifacts against the saved manifest.

```bash
root=$PWD
out=$(mktemp -d)
cd "$root/experiments/X-02"
"$root/workflow/run-cpu" --receipt "$out/worker.json" -- bash -eu -c '
    cargo test --locked --offline
    cargo run --locked --offline -- "$1/corpus"
' bash "$out"
(cd "$out/corpus" && sha256sum -c "$root/experiments/X-02/runs/latch-v1/generated.sha256")
```

The [worker receipt](runs/latch-v1/worker.json) and [input hashes](runs/latch-v1/inputs.sha256) bind the run to the source and CPU policy. Terra independently reconstructed every trace, checked both exports and compared the repeated output bytes. [Independent verification](terra/verification.md) It used Rust and Cargo 1.100.0 with edition 2024. [Reproduce the independent audit](terra/reproduction.md)
