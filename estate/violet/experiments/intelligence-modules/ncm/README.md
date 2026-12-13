# Next Concept Model adapters

The adapters run the released generator, learned tokenizer and evaluation settings on CPU. The scoped Bubblewrap runtime mounts the selected checkpoint, its upstream implementation, the source-only JSONL input and a fresh output directory. The registry pins the checkpoint and GPT-2 tokenizer digests. [Public checkpoint catalog](../../public-models/catalog.json)

| Model selector | Request case | Prediction |
| --- | --- | --- |
| `xsum` | `article` with `text` | `summary` with `text` |
| `tinystories` | `story_seed` with integer `seed` | `story` with `text` |
| `sudoku` | `sudoku_board` with 81 row-major ASCII digits in `cells`, using zero for blanks | `sudoku_solution` with decoded `cells` |

Each input row has an opaque string `id` and a `case` with a `kind` and its payload. Each prediction row preserves the ID and contains a `prediction` with a `kind` and its payload. The standalone TinyStories adapter accepts PyTorch's full manual seed range. The shared registry accepts the nonnegative signed 64-bit subset.

XSum encodes the first 512 GPT-2 token IDs and pads the prefix on the right. The released decoder adjusts token frequencies and penalizes near repetitions before removing EOS and padding. TinyStories resets the RNG for each request, samples level zero from the released unigram and generates one story per seed at batch size one. Sudoku adds the native row delimiters and BOS tokens, then removes the row delimiters from the decoded output. The trace preserves the native prefix and decoder token IDs for each case.

## Running locally

Launch from the Violet root with the pinned checkpoint, source and dependencies staged under the public registry. Use fresh output and worker-receipt paths.

```sh
workflow/run-cpu --receipt "$receipt" -- \
    python3 -B experiments/intelligence-modules/ncm/sandbox.py \
    adapter xsum "$cases" "$output"
```

The sandbox writes `predictions.jsonl` and `trace.jsonl`. Replace `adapter` with `direct` to write `native.jsonl` for XSum or TinyStories. The direct runner pins the upstream generation shard and adapts its device to CPU and its dataset loading to source-only requests. Compare the prediction objects and raw decoder IDs from the two independent executions. For conditioned XSum, compare the actual 512 prefix IDs as well.

The adapter defaults to four PyTorch intra-op CPU threads and a maximum native group width of 16. Set `--threads` and `--batch-size` to choose explicit values. One loaded model serves the file's ordered requests. TinyStories reseeds each request and generates at width one.

Use `observe` with `--batch-size 1` to trace the first public request. The trace marks model initialization and instrumented latency separately, gives the native parameter name and digest for selected live weights, and records the sampled codes, residual states and decoded outputs at each applicable scale. Tensor statistics include shape, dtype, finiteness, norm and a bounded sample digest. The diagnostic measures the instrumented path with extra tensor reads.
