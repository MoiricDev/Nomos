# MultiPL-E Rust adapter conformance

The pinned `nuprl/MultiPL-E` HumanEval Rust test release at `28441b6024e71d4a1c1c0f6bf171c935cd5a43f2` has 156 distinct original problem IDs. Exclude ID 0, used by the first pilot, then take the first four eligible IDs in numeric order. [The frozen selection](selection.json) records both exact field hashes for each of the four records. [Pinned dataset](https://huggingface.co/datasets/nuprl/MultiPL-E/tree/28441b6024e71d4a1c1c0f6bf171c935cd5a43f2/humaneval-rs)

The matrix contains four hand-written controls per task. A correct body must pass, a compiling wrong answer must fail at runtime, an invalid type must fail compilation, and a compiling body that sleeps 90 seconds must hit the five-second execution deadline. The Violet adapter distinguishes a 15-second compile deadline, which is outside this matrix. Both evaluators receive the identical prompt/body/test bytes and use the installed Rust 1.100.0 compiler with upstream submission flags. The Violet adapter itself uses edition 2024.

The comparison calls the unmodified upstream Rust `eval_script` function at `3025a531af7450e7df8b96fe0440e9804480bbad`. It normalizes the upstream labels for runtime exception, syntax error and timeout, and checks that the timeout occurred during execution. Upstream archive SHA-256 is `2652f2e3b164aebd126336d278d236be4424427a16854b7b4bd43e114192dc1b`. The archive and sample data are MIT. [Pinned evaluator](https://github.com/nuprl/MultiPL-E/blob/3025a531af7450e7df8b96fe0440e9804480bbad/evaluation/src/eval_rust.py) · [License](https://github.com/nuprl/MultiPL-E/blob/3025a531af7450e7df8b96fe0440e9804480bbad/LICENSE)

## Reproduce

Follow the [transfer acquisition](../README.md) to acquire the pinned `mp.parquet` and PyArrow 23.0.1. From the Violet root, with `work` set to a private fresh directory, `parquet` set to that downloaded file, and `python_with_pyarrow` set to the isolated interpreter, run:

```bash
pilot=$PWD/experiments/local-transfer/multipl-e
ref=3025a531af7450e7df8b96fe0440e9804480bbad
curl --fail --silent --show-error --location \
    "https://codeload.github.com/nuprl/MultiPL-E/tar.gz/$ref" -o "$work/upstream.tar.gz"
printf '%s  %s\n' 2652f2e3b164aebd126336d278d236be4424427a16854b7b4bd43e114192dc1b \
    "$work/upstream.tar.gz" | sha256sum --check
mkdir "$work/upstream" "$work/results"
tar xf "$work/upstream.tar.gz" -C "$work/upstream" --strip-components=3 \
    "MultiPL-E-$ref/evaluation/src/eval_rust.py" "MultiPL-E-$ref/evaluation/src/generic_eval.py"
"$python_with_pyarrow" -B "$pilot/stage.py" "$parquet" "$work/staged" > "$work/manifest.json"
mv "$work/manifest.json" "$work/staged/manifest.json"
workflow/run-cpu --receipt "$work/worker.json" -- timeout 90 "$pilot/compare" \
    "$work/staged" "$work/results" "$work/upstream" > "$work/conformance.log" 2>&1
```

The offline comparison mounts the declared system runtime, Rust toolchain, frozen controls, selected rows and two upstream evaluator files. It runs one fixture at a time, with the network disconnected. The grader runs only the pinned trusted controls. A future candidate-generation process should receive just `staged/candidate/`. Keep raw programs, tests, controls, the upstream grader and result logs in grader custody. A matching matrix provides evaluator conformance for this subset. It provides no model pass@1 result.
