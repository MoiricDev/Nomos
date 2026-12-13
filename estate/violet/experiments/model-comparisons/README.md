# Planning and structured editing campaigns

The planning study compares an empirical table, a gated recurrent predictor and a recurrent
predictor with a stop-gradient latent prediction objective. All three select from the same
deterministically generated action programs, then an independent transition function checks
terminal goal success at 1, 3, 5 and 10 actions. The two neural planners have the same parameters.
They fit 32 and 26 epochs respectively so the dense training forward work differs by less
than 1%. The operation estimate counts dense multiply-accumulates. Activation, memory,
optimizer, compilation and launch effects still require measured resource and timing receipts.

The editing study compares an empirical grammar repairer with two equal-width learners.
The left-to-right control fills one slot at a time in program order. The masked editor
ranks all remaining positions by confidence and uses the chosen token when filling later
slots. Programs must keep their length, grammar and immutable tokens. The independent
transition model checks behavior from the hidden initial states. The current campaign
scores one proposed edit per arm and reports fit and inference time separately.

## Freeze, run and score

Use the capacity-matched transition release and a private disk directory. Prepare runs
from the project root. The Rust binary only opens its public configuration. The scoring
command separately opens the evaluator data. Matching cases are grouped within partitions.
Train and development inputs are excluded from held-out use after the model transformations.
Object and action names are canonicalized before modeling. Novel object names exercise that
canonicalization under the same mechanism family. Standard planning cases give one observed
action before the goal query. Cases sourced from longer traces give two observed actions.
This condition jointly changes the source trajectory and observed context length. Goal
horizons of 1, 3, 5 and 10 actions are evaluated within each condition.

```sh
study=experiments/model-comparisons
release=/data/violet/corpora/capacity-matched-v1/first
campaign=/data/violet/campaigns/planning-editing-development
receipts=/data/violet/campaigns/planning-editing-development-runs
target=/data/cargo-target/violet-model-study-cpu

./workflow/run-cpu -- python3 -B "$study/campaign.py" prepare "$release" "$campaign"
./workflow/run-cpu -- cargo build --jobs 2 --locked --offline \
    --manifest-path "$study/Cargo.toml" --target-dir "$target"
"$study/run-campaign" "$campaign" "$receipts" "$target/debug/violet-model-study" \
    --label planning-editing-dev
./workflow/run-cpu -- python3 -B "$study/campaign.py" score "$campaign" \
    "$receipts/predictions" "$receipts/score.json"
```

A full development score freezes the strongest control for each study. Pass that score as
`--controls` to another preparation with `--stage heldout`. A short `--pilot` uses one seed and
one epoch and cannot freeze controls. Capture independent behavioral validation clock samples
using `campaign.py time-validation` with the same campaign and prediction directories. Give
the telemetry to `campaign.py score --validation-timing FILE`. The matched-time editing test
uses a common one-proposal deadline from the strongest control's largest development p95,
rounded up to full milliseconds, with a 1 ms floor. Late edits count as failures. Fit time
and estimated compute remain separate. For CUDA, build under the CPU worker using
`build-cuda TOOLKIT_ROOT NEW_RECEIPT_DIR CARGO_TARGET_DIR`. Use a current GPU gate,
the tracked build receipt, and the committed configurations from the matching campaign.
Give the runner `--gpu-gate`, `--gpu-toolkit` and `--build-receipt`. Keep mutable attempts in
a separate directory.

Every seed and study forms one block. The runner retains failed or interrupted attempts,
restarts their whole block, and skips only a completed block with matching file and binary
hashes. It submits each terminal receipt to FabricO11y with the run, arm, seed, dataset
and evaluator identifiers. Delivery readback and failures remain beside each receipt.
`--no-report` is available for offline replay.

The scoring output preserves paired accuracy, safety violations, training update counts,
parameters, arithmetic estimates and timing. GPU promotion requires the selected backend
and comparable workstation conditions. The editing deadline combines the model's one
proposal and independent behavioral validation. The held-out scorer requires a strictly
positive deadline-success difference in every seed for an editing advance. It does not
represent amortized training cost. A one-seed pilot establishes execution feasibility.

## Findings on the capacity-matched worlds

The selected Candle backend completed 30 development runs and 30 held-out runs. The
holdout includes 697 planning cases and 123 editing cases over five seeds. Both
workloads used the same wrapper and gate. The largest sampled worker device charge was
176,074,208 bytes, and the largest worker RAM peak was 348,340,224 bytes. [Development
score](runs/capacity-matched-development-v2/score.json) · [Held-out
score](runs/capacity-matched-heldout-v1/score.json)

| Study | Frozen control | Candidate | Control | Paired difference |
| --- | --- | ---: | ---: | ---: |
| Planning goal success | Empirical table | 16.98% | 30.04% | −13.05 percentage points (95% paired interval −14.84 to −11.26) |
| Editing behavioral success | Grammar repairer | 31.56% | 44.00% | −12.43 percentage points (95% paired interval −13.40 to −11.26) |
| Editing success within 1 ms | Grammar repairer | 30.65% | 44.00% | −13.34 percentage points |

Neither candidate met its advancement criterion. Both preserved the tested action and
edit constraints. These outcomes apply to this finite corpus, the fixed program-search
budget, the model sizes, and the selected workstation backend. Latent planning and
editing extensions remain contingent on evidence of improvement. The archive includes
case-independent manifests, artifact digests, launch receipts, and measured validation
latency. Raw predictions and the evaluator keys live in the private campaign directories.
