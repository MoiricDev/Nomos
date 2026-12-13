# Public benchmark transfer pilot

This pilot tests whether Violet can stage published tasks and reproduce their grading locally. The controls are hand-written programs and a proposed patch. Their outcomes measure runner correctness and resource fit. ARC-AGI-2 stays reserved until a compatible local reasoning model is available.

| Benchmark | Selected input | Replay |
| --- | --- | --- |
| CLRS-Text | Paper evaluation split `test_1`, zero-based row 20, BFS, graph length 24 | The published prompt and answer bytes, with a local Rust solver and an exact-text check. No CLRS-30 training or scoring run. |
| MultiPL-E | HumanEval Rust test split, `HumanEval_0_has_close_elements` | The published prompt and test tail, assembled with a hand-written Rust body and a constant-false control. |
| Multi-SWE-bench | `tokio-rs__bytes-543`, base `f514bd38dac85695e9053d990b251643e9e4ef92` | The official instance image and test patch, with a Violet conversion patch. A separate Rust 1.100 functional derivative checks the exact base without Docker. |

The selected task data URLs, revisions and byte checksums are pinned in [sources.tsv](sources.tsv). The CLRS-Text data are Apache-2.0, MultiPL-E is MIT, and ByteDance's Multi-SWE-bench data card declares CC0 for its rights and preserves the source projects' licenses. The Multi-SWE-bench harness is Apache-2.0 and this Bytes revision is MIT. [CLRS-Text test card](https://huggingface.co/datasets/smcleish/CLRS-Text-test/blob/83205bf85c630749da410e784226364cf4a2d7eb/README.md) · [MultiPL-E card](https://huggingface.co/datasets/nuprl/MultiPL-E/blob/28441b6024e71d4a1c1c0f6bf171c935cd5a43f2/README.md) · [Multi-SWE-bench card](https://huggingface.co/datasets/bytedance-research/Multi-SWE-bench/blob/56ff018c04a38e27ada1e9d0a6d5839a51f88f0d/README.md) · [Harness license](https://github.com/multi-swe-bench/multi-swe-bench/blob/24f493f8a103e72312ded4f6b9c89f081d69cb09/LICENSE) · [Bytes license](https://github.com/tokio-rs/bytes/blob/f514bd38dac85695e9053d990b251643e9e4ef92/LICENSE)

## Acquisition and staging

Run from the Violet repository root. For this CPython 3.14 Linux x86-64 host, the PyArrow 23.0.1 wheel can be installed in an isolated environment from the pinned hash below. Podman acquisition is separate from evaluation.

```sh
pilot=$PWD/experiments/local-transfer
work=$(mktemp -d /tmp/violet-transfer.XXXXXXXX)
uv venv --python /usr/bin/python "$work/deps"
printf '%s\n' 'pyarrow==23.0.1 --hash=sha256:4982d71350b1a6e5cfe1af742c53dfb759b11ce14141870d05d9e540d13bc5d1' > "$work/requirements"
uv pip install --python "$work/deps/bin/python" --require-hashes -r "$work/requirements"
"$pilot/acquire" "$work/raw"
"$pilot/swe-image" pull
"$work/deps/bin/python" -B "$pilot/stage.py" "$work/raw" "$work/staged" > "$work/staged.sha256"
```

The solver-facing export is only `staged/candidate/`. It contains one question, one Rust prompt, and the Bytes task summary plus the exact source archive contents with no Git history. Keep `raw/`, `staged/grader/`, controls, run logs, and the official image in the grader environment. The reference fix and unrelated rows stay in the private acquisition directory. The replay and the official image are trusted grader tools for the predefined controls. Generate candidate proposals in a separate environment using only the candidate export, without repository history, reference answers, grader data, or the official image. Keep raw datasets, grader logs and predictions outside Git. Preserve hashes, resource receipts and summarized outcomes in `runs/`.

## Offline replay

Use the installed Rust 1.100.0 toolchain for Violet's Rust controls. The official image supplies its own pinned Rust compiler and cached Cargo inputs. The image scorer verifies the worker cgroup from inside the container before evaluating and uses a disconnected network, an exact cached image, offline Cargo and a single Cargo build job.

```sh
toolchain=$(dirname "$(dirname "$(rustup which --toolchain 1.100.0 rustc)")")
workflow/run-cpu --receipt "$work/controls.json" -- \
    bwrap --unshare-net --ro-bind /usr /usr --symlink usr/bin /bin \
    --symlink usr/lib /lib --symlink usr/lib64 /lib64 --dev /dev \
    --proc /proc --tmpfs /tmp --ro-bind "$toolchain" /toolchain \
    --ro-bind "$pilot" /pilot --ro-bind "$work/staged" /staged \
    --setenv HOME /tmp --setenv TMPDIR /tmp --setenv PATH /toolchain/bin:/usr/bin \
    --chdir / -- /pilot/replay /staged > "$work/controls.log" 2>&1
workflow/run-cpu --receipt "$work/preflight.json" -- timeout 20 "$pilot/swe-image" preflight
workflow/run-cpu --receipt "$work/image.json" -- timeout 100 "$pilot/swe-image" evaluate \
    > "$work/image.log" 2>&1
python3 -B "$pilot/grade-swe.py" "$work/staged" "$work/image.log"
```

The Bytes candidate is an allocation-and-copy implementation. It checks the conversion API and shared-buffer behavior, while the linked issue also asks about reusing unique allocations. Passing the published functional tests establishes compatibility with those tests. The image replay uses the upstream test patch and Cargo commands with offline and locking flags, then checks the release test names. The pilot reports a single task outcome without running the full upstream orchestration or reporting a benchmark score.
