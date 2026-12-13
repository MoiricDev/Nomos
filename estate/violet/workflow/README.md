# Run and resume Violet research

Use the ordered [study ledger](ledger.json) to choose the next decision. Each row names the scientific prerequisites, accountable model, current state, acceptance criterion, evidence on disk, scoped outcome when measured, and next action. An empty evidence list means that the study has no recorded result. The directory for new receipts is `experiments/<study>/runs/<run-id>/`. The Git revision pins the plan and input hashes identify the dataset. [Workstation policy](policy.json) · [Experiment design](../experiments/README.md)

## Handoff

| Role | Responsibility | Output |
| --- | --- | --- |
| GPT-6.2 Astra · principal investigator | Consult `gpt-6.2-astra` at `xhigh` when uncertainty could change the decision or a new algorithm, concept, solution or optimization is needed. Specify the hypothesis, evidence and budget for a decisive comparison. | Preregistration, scoped decision and next eligible study |
| GPT-6 Luna · independent specification | Use `gpt-6-luna` to derive expected behavior, build public development fixtures and identify counterexamples from a specification. | Dated fixture with provenance and a separate development key |
| GPT-6.2 Sol · implementation | Use `gpt-6.2-sol` for the smallest reference, model or adapter that answers the frozen question. | Pinned candidate and worker receipt |
| GPT-6.1 Terra · verification | Use `gpt-6.1-terra` to own hidden inputs, replay frozen outputs and check bounds, scores and counterexamples. | Independent evidence tied to revision and hashes |

For an xhigh consultation, give Astra one decision to resolve, the precise source revisions or result rows, the strongest competing explanations, and any fixed constraints or budget. Request a concrete output such as an algorithm, a counterexample or the smallest experiment that distinguishes the alternatives, with its success and stop conditions. A periodic evidence snapshot can be recorded and verified automatically. A new xhigh call needs a scientific or engineering question that the snapshot changes.

1. Sol selects eligible work under the frozen plan and records the comparison, baseline, falsifier and budget. Escalate a consequential unresolved design decision to Astra. The agent models assist research through their provider. All scored model inference, compiled programs and grading run on Fedora.
2. Commit development fixtures before candidate changes. A new confirmatory cohort uses fresh families and a separate local grading directory. Candidate processes receive only their declared projection. Freeze predictions before opening the evaluator.
3. Use one foreground worker for research commands, including builds. Checkpoint at bounded intervals. Record a stop or interruption and the last valid checkpoint. A restored run must match the pinned corpus, revision, RNG and scorer.
4. Terra independently checks the pinned result. Sol records decisions implied by a frozen criterion. Record Astra’s rationale when the work required a scientific consultation. Use `pilot_verified` for reproduced partial evidence, `complete` when the protocol criterion is met, `not_promoted` for a finished comparison that missed it, and `inconclusive` when the evidence cannot distinguish the alternatives. Update the ledger, rebuild the knowledge index and commit them together.

## Version control and local evidence

Use `jj git clone https://github.com/kmosoti/violet.git violet` for a new authorized checkout. In the existing colocated repo, use `jj new main` to start work and `jj bookmark create study/<name> -r @` for a study. After a commit, move the bookmark to its reviewed revision with `jj bookmark set study/<name> -r @-`. Use `jj git push --bookmark study/<name>` to publish it to the private remote. Verify ancestry before advancing main.

Every run identifies its study, revision, dataset and evaluator hashes, exact arguments, hardware, effective limits, status and measured peak resources. Keep raw predictions, new hidden evaluation keys, locally staged inputs and weights under private directories in `/data/violet/`. Publish the recipe and scoped evidence needed for independent replay. [Offline study protocols](../research/local-benchmarks/README.md) · [Local replays](../experiments/local-benchmarks/)


## FabricO11y reporting

After the worker closes its receipt, report the attempt with its human-readable study name and unique run ID. For comparisons, use the frozen dataset and evaluator SHA-256 digests and identify the arm and seed. Reuse the same metadata when retrying an attempt.

```sh
./workflow/report-run "$receipt" --study 'Multi-step planning' --run-id "$run_id" \
    --arm "$arm" --seed "$seed" --dataset-sha256 "$dataset_hash" --evaluator-sha256 "$evaluator_hash" \
    --result-sha256 "$prediction_hash"
```

The reporter distinguishes Spindle custody from Fabric query visibility. The collector normally flushes projected logs every minute. Exit status 2 means the attempt is pending. Retry the same command after the service recovers. Use `./workflow/report-run --summary --since 1h` for a distinct run view. Raw receipts, predictions, checkpoints, grading keys and datasets stay in Violet's run archives. Use a fresh output directory under `/data/tmp` to check the live path with `./workflow/verify-fabric-reporting "$output"`. [Live reporting checks](../experiments/fabric-reporting/runs/live-local-20261118/verification.json)

When a run exposes a needed FabricO11y change, open an issue with the observation, a minimal synthetic reproduction and a check for the fix. Use the issue number in a local Jujutsu bookmark under `stack/`, based on the current `develop` branch. Follow FabricO11y's development checks and independent review procedure. Public reports use synthetic examples and aggregate results that contain no Violet artifacts or workstation identifiers. [FabricO11y contribution workflow](https://github.com/kmosoti/FabricO11y/blob/develop/AGENTS.md)

## Workstation command

From the project root, this checks the knowledge base under the aggregate RAM ceiling. Add `--receipt PATH` before `--` to retain the worker readback. Paths must be fresh for each attempt.

```sh
./workflow/run-cpu -- python3 -B knowledge/build.py --check
```

Pass `--physical-cores N` before `--` on a CPU launch to pin the workload and its children to one allowed logical CPU per physical core. The worker selects the lowest allowed logical CPU for each socket and core pair. It verifies the applied mask before starting the command. The receipt's `cpu_placement` records selection and affinity readback. CPU receipts also record `command_cpu` with the service cgroup's CPU time during the foreground command, its wall time and the ratio in CPU core-equivalents.

The exact clean-checkout replay of the first two pilots is recorded with their [independent verification](../experiments/X-02/terra/reproduction.md).

Press Ctrl+C in the launching terminal or run `systemctl --user stop violet-research.service` to stop the worker and its children. The [worker regression test](test_worker.py) checks interrupt handling, concurrent launch refusal and receipt preservation. Run it with `python3 -B workflow/test_worker.py` while the worker slot is free. Use `run-cpu` for CPU-only workloads. The GPU launcher uses the same manually launched user service by default. [Workstation limits and measurements](../research/workstation.md)

## GPU qualification and parity

The [Fedora maintenance procedure](fedora/README.md) provisions the driver, CUDA SDK and scoped root-owned helper. Once installed, the helper runs without prompts from the Violet user service. The computer must expose the NVIDIA device-memory controller. A user manager configured to linger can run Violet without a graphical login.

A scheduled GPU job can omit `--gate`. The launcher verifies the cached qualification for the current boot, driver, CUDA SDK and worker. If the configuration changed or the proof cannot be validated, it prepares the probe with the pinned, offline toolchain and runs all six X-00 trials before starting the job. The same path is available for an explicit readiness check.

```sh
./workflow/qualify-gpu X-00 --ensure
./workflow/run-gpu --receipt "$receipt" --build-receipt "$build" -- "$candidate"
```

Set `VIOLET_CUDA_HOME` or pass `--toolkit` to select a verified SDK explicitly. Otherwise the launcher uses `~/.cache/violet/cuda-13.5` when it exists, then `/usr/local/cuda-13.5`. Automatic matrices and incomplete attempts stay in the local X-00 `.auto` directory. Use a fresh named matrix to archive a qualification for review, and pass its gate and the same toolkit to X-01.

```sh
./workflow/qualify-gpu X-00 <fresh-id>
./workflow/qualify-gpu X-01 <fresh-parity-id> --gate experiments/X-00/runs/<fresh-id>/gate.json
```

The X-01 v2 build receipts are the default. Use the preregistered CUDA 13.4.3 fallback for both X-01 backends after a demonstrated 13.5 compatibility failure. A busy worker, insufficient desktop headroom, a missing SDK or a failed check leaves the GPU workload pending for a subsequent launch. [X-01 component and build evidence](../experiments/X-01/README.md)

## Campaign dispatch

Use one private archive under `/data/violet/` for the campaign. Import prior terminal receipts with their phase. An approved job manifest lists an ID, phase, clean immutable Git revision and working directory, prerequisite job IDs, exact argument array, absolute input paths and SHA-256 digests, expected attempt-relative outputs, and maximum worker seconds. Put `{attempt}` in an argument to select its fresh attempt directory.

```sh
./workflow/campaign-dispatch "$archive" import-receipt qualification "$receipt"
./workflow/campaign-dispatch "$archive" status
./workflow/campaign-dispatch "$archive" run "$reviewed_manifest"
```

The dispatcher checks the phase allowance and prerequisites, then launches one paired block via the Fedora worker. A completed block can be reused only after checking the archived hashes. An interrupted block retains its receipt and may retry once with `--infrastructure-retry "$reason"` within the original allowance. A missing or unfinished receipt requires `reconcile-missing "$job_id" "$reason"` after the worker is inactive. Reconciliation retains the abandoned attempt and charges its reservation. Report the terminal worker receipt and reconcile Fabric visibility with the same run ID. [Campaign phases and caps](../research/local-benchmarks/campaign-v1.md)
