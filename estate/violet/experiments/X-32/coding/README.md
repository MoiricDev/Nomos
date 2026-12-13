# Rust coding workflow

The coding workflow admits eight pinned MultiPL-E Rust functions and four standalone graph and streak repair programs. Both proposers receive the same public records with `id`, `kind` and `prompt`. Each returns one complete Rust source candidate per case. Frozen candidates contain `id`, `kind` and `source`. The evaluator owns the published assertions and the separate held program inputs and expected stdout. [Roster custody](../verification/custody.md)

Qwen2.5-Coder-0.5B-Instruct uses greedy chat generation for a complete function definition or standalone program. Open-dCoder-0.5B uses its released diffusion decoder for a function-body continuation or a complete program. Function extraction follows the published MultiPL-E completion boundary for the continuation arm. Both arms retain every emitted token. Each load runs offline in FP32 with six intra-op threads, one inter-op thread and a per-case seed of zero. The prompt cap is 768 tokens, with no truncation. The completion budgets are 192 tokens for a function and 320 tokens for a program. The native sampler, output framing and architecture differ between the checkpoints.

Use the bounded CPU worker and pass a fresh output directory to freeze model candidates. The runner checks the public input digest and tool sources against the Git revision, verifies the mounted checkpoint files, and rechecks weight hashes after execution. `--model` can request one checkpoint for an individual case or an answer-free batch.

```sh
./workflow/run-cpu --receipt "$worker_receipt" -- \
  python3 -B experiments/X-32/coding/propose.py \
  --public "$roster" --public-sha256 "$roster_sha256" \
  --registry "$registry" --venv "$venv" --output "$proposals"
```

Call the driver with the frozen proposal archive and the independent grader. Verification effects receive the exact bytes sealed by the proposal callback. The Rust reducer selects the first passing proposal in Qwen then Open-dCoder order. The stateless control calls the same offline grader on the same source bytes and uses that order directly. Its estimates for the two standalone models count their respective independently graded proposals. A passing verdict records behavior on the frozen checks. Public benchmark prompts and assertions can overlap model pretraining.

```sh
./workflow/run-cpu --receipt "$worker_receipt" -- \
  python3 -B experiments/X-32/coding/driver.py \
  --public "$roster" --public-sha256 "$roster_sha256" \
  --proposal-archive "$proposals" --proposal-receipt-sha256 "$proposal_receipt_sha256" \
  --core "$core" --grade-script "$grader" --grader-sha256 "$grader_sha256" \
  --held "$held_key" --held-sha256 "$held_sha256" --output "$comparison"
```

The result records checkpoint loads, native requests, generated tokens, native generation CPU and wall time, transport calls, verification calls and elapsed time for both selection paths. Shared native generation is measured once. The ordered runs give descriptive wall timings. The private evidence directory contains the journal, sealed receipts, raw model outputs and native grader diagnostics.

Run `python3 -B -m unittest discover -s experiments/X-32/coding -v` to check proposal framing, custody and the stateless selection rule.
