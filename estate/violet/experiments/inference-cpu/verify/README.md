# Independent Sudoku NCM readback

This tool reads native predictions and traces rather than calling the model. Supply a JSON manifest with an input path, a terminal CPU worker receipt, optional expected worker source revision, and two or more named arms. Each arm points to the prediction and trace JSONL generated from the same ordered input. The first arm is the reference. Example:

```json
{"input":"/absolute/cases.jsonl", "worker_receipt":"/absolute/run.worker.json", "source_revision":"40-character-git-commit", "arms":[
  {"name":"reference", "predictions":"/absolute/reference.predictions.jsonl", "trace":"/absolute/reference.trace.jsonl"},
  {"name":"candidate", "predictions":"/absolute/candidate.predictions.jsonl", "trace":"/absolute/candidate.trace.jsonl"}
]}
```

Compile offline with the pinned Rust toolchain under `workflow/run-cpu`, and run the binary under the same bounded worker policy. Capture stdout to a fresh file; errors go to stderr and return a nonzero exit. The verifier checks ordered, distinct request IDs; Sudoku input shape; output and trace counts and IDs; the native decoded-to-prediction mapping; nonempty integer token sequences; and a successful terminal receipt. It hashes each input artifact and reports per-arm counts of prediction, prefix, raw-token and decoded differences from the first arm. Differences are measurements, not verifier errors: inspect the counts when deciding parity. Worker elapsed time is the entire worker, not a per-arm benchmark. The receipt identifies the worker invocation but does not itself cryptographically bind its output files; preserve the manifest, raw files, and readback together. Include every measured pass as an arm to establish parity across all passes.

The protocol fixes the 16-board input and archived reference hashes; the verifier refuses a different reference. The optional manifest revision must match the worker receipt. The `pooled` binary checks the four blocks and seed probe: `pooled POOL_DIR ARCHIVE_DIR CASES WORKER_RECEIPT`. It independently joins all native and CLI predictions and full traces against the archived 16 ordered rows, checks shard reconstruction, process-start logs, reported artifact hashes, trial order and finite timing, and compares pooled TinyStories against separate runs for both seeds. It reports the measured wall intervals; it does not infer that the worker's single peak belongs to an individual arm.

Run `python3 -B interface_test.py PATH_TO_VIOLET_MODULES` under the worker to exercise the typed `invoke-many` boundary with a mock launcher. This does not run a model.
