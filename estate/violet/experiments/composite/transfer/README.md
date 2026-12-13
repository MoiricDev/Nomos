# Published Rust transfer

The grades cover frozen local subsets of HumanEvalFixDocs Rust and Multi-SWE-bench Rust. Public packets contain one repair task and its permitted context. The private grader uses published tests from the pinned release. Each attempt returns one Rust function body or one Git diff. Use the complete frozen manifest as the denominator, including missing or invalid attempts.

| Stage | Public context | Native grading |
| --- | --- | --- |
| HumanEvalFixDocs Rust | Published Rust declaration and documentation with the published buggy body. | Cargo 2021 manifest from the upstream evaluator, pinned dependency lock, Rust 1.100.0, and unchanged published assertions. The replacement enters the fixed function as a single Rust block expression. |
| Multi-SWE-bench Rust | A reviewed, benign issue summary and numbered source windows from the exact base commit. | The digest-pinned official OCI image, packaged lockfile, original test patch, and the image's native Cargo test command with offline, locked, single-job execution. |

The repository stage supplies source windows and restricts edits to the listed Rust files. Its result is a scoped, base-context subset score. Candidate inference sees only the corresponding `public/<stage>/` packets and public manifest. Keep the raw datasets, private manifests, images, tests, reference controls, and logs in the evaluator's custody.

## Acquisition and qualification

Run from the Violet repository root. The acquisition script verifies the downloaded sources against the pinned hashes and can fetch the OCI images. For Parquet staging use the existing DuckDB 2.0.0 Python environment or another environment with that version installed. Local dependency acquisition and OCI pulls run before offline grading.

```bash
umask 077
root=/data/violet/composite-v1/transfer
adapter=experiments/composite/transfer
toolchain=$(dirname "$(dirname "$(rustup which --toolchain 1.100.0 rustc)")")
duckdb_python=/data/violet/terra-transfer-duckdb-v1/bin/python

python3 -B "$adapter/acquire.py" "$root" --images
mkdir -p "$root/deps/humaneval/src/bin" "$root/deps/cargo" "$root/receipts"
cp "$adapter/humaneval-Cargo.toml" "$root/deps/humaneval/Cargo.toml"
cp "$adapter/humaneval-Cargo.lock" "$root/deps/humaneval/Cargo.lock"
printf 'fn main() {}\n' > "$root/deps/humaneval/src/bin/test.rs"
(
    cd "$root/deps/humaneval"
    CARGO_HOME="$root/deps/cargo" "$toolchain/bin/cargo" vendor --locked "$root/deps/vendor"
)
"$duckdb_python" -B "$adapter/humaneval.py" --root "$root" stage
flock "$root/../worker.lock" workflow/run-cpu --receipt "$root/receipts/he-controls.worker.json" -- \
    python3 -B "$adapter/humaneval.py" --root "$root" --toolchain "$toolchain" \
    qualify "$root/qualification/humaneval"
python3 -B "$adapter/humaneval.py" --root "$root" \
    freeze "$root/qualification/humaneval/qualification.jsonl"

python3 -B "$adapter/swe.py" --root "$root" stage "$root/../proposals/upstream/commitpack-rust.jsonl"
```

For each reviewed SWE instance, qualify `base`, `broken`, and `gold` in separate worker leases. The base run establishes a usable native environment and passes published regression tests. Applying the test patch alone must produce a named fail-to-pass failure. Applying the published fix and tests must pass every published test group. The grader also rejects a patch entering the test tree. Incomplete controls stay in the qualification record and do not enter the frozen denominator.

```bash
flock "$root/../worker.lock" workflow/run-cpu --receipt "$root/receipts/$case-$mode.worker.json" -- \
    python3 -B "$adapter/swe.py" --root "$root" qualify "$case" "$mode" "$root/qualification/swe"
python3 -B "$adapter/swe.py" --root "$root" freeze "$root/qualification/swe"
```

HumanEvalFix excludes original IDs 0 through 4 because earlier MultiPL-E studies used them. Among the remaining 159 tasks, admission requires the original canonical body and replacement-form canonical body to pass and the broken body to fail by compile error or a named test failure. A compile error, a runtime timeout, and an early successful process exit are separate negative controls. The runtime sandbox exposes the compiled executable and system runtime. Cargo sees only the one test source, vendor directory, fixed manifest and writeable build output.

The Multi-SWE-bench release contains 239 Rust entries across ten repositories. The [preselected scope](swe-review.json) covers ten reviewed issue contexts and excludes the already exercised Bytes instance and its base revision. Before admission, compare base, head, and merge revisions and reported issue numbers against the pinned public CommitPackFT Rust shard. The rule admits at most two qualified issues per repository. The official images provide their own Rust toolchain and dependency closure. For prepared images with a tracked Cargo.lock change, the grader verifies the exact packaged lockfile digest and rejects other tracked source drift. Podman checks cgroup membership before running the tests and uses a disconnected network.

## Candidate grading

Provider batches consume `public/humanevalfix.jsonl` or `public/swe.jsonl`. Each line carries an ID, repository or benchmark family, packet path and packet SHA-256. The grader binds responses to the frozen cases and accepts one provider response per case. Each grade takes place inside the bounded CPU worker.

```bash
python3 -B "$adapter/humaneval.py" --root "$root" --toolchain "$toolchain" \
    grade-batch "$responses" "$results" --jobs 4
python3 -B "$adapter/swe.py" --root "$root" grade "$case" "$response_json" "$result_json"
```

HumanEvalFix batch input is a provider JSONL file or a directory containing one `<id>.json` per task. For a single HumanEvalFix grade, use `grade ID RESPONSE_JSON RESULT_JSON` with the same root and toolchain flags. The single graders accept `{"result":{"body":"…"}}` and `{"result":{"diff":"…"}}`, respectively. The SWE grader also accepts provider JSONL and selects the matching case. Native tests share an executable with candidate code. The test processes run offline and their pass marker must be present, so an early exit alone does not qualify.

Run the public-only compatibility screen with `compatibility.py STAGE PUBLIC_MANIFEST OUTPUT_DIR`. The frozen X16 candidate consumes a typed expression with three to six binary choices and four public example pairs over `[-4,4]`. The screen records each native case's incompatibility and charges an abstention over the native denominator. A new projection that changes the task or supplies new expected examples needs separate preregistration.

## Pair native observations

A paired comparison uses the registered stage manifest and every registered arm.
For a native arm, name the frozen response JSONL, the native results JSONL or
case-result directory, and the bounded worker receipts that produced those
results. For an incompatible X16 arm, name the complete compatibility screen's
`cases.jsonl`. Store the arm evidence configuration outside the candidate view.

```json
{
  "schema": 1,
  "arms": {
    "local-control": {
      "kind": "compatibility_abstention",
      "screen": "/private/compatibility/cases.jsonl"
    },
    "luna-low": {
      "kind": "native",
      "responses": "/private/luna-attempts.jsonl",
      "results": "/private/native-grades/results.jsonl",
      "worker_receipts": ["/private/native-grades.worker.json"]
    }
  }
}
```

```bash
python3 -B "$adapter/paired.py" --root "$root" --stage "$stage" \
    --cohort "$archive/cohorts/$stage.json" --arms "$arm_evidence" "$paired_output"
```

The converter writes `scores.jsonl` and `graded.json`. It requires every frozen
ID and arm, binds each native result to the first candidate response and
private case, and checks the immutable grader source and worker invocations.
The coordinator can verify the score, cohort and public manifest digests and the
registered source revision against `graded.json`. Read measurements named
`native_correctness` as native tests of one proposed response. A native arm's
first success and coverage therefore coincide. Measurements named
`typed_representability` record explicit abstentions over the same denominator.
They carry no native-test result or candidate runtime. A missing native response
and an incompatible typed contract have separate status counts.

## Upstream sources

- HumanEvalPack at `9a41762f73a8cb23bb5811b73d5aab164efcf378`, MIT. [Pinned HumanEvalPack Rust release](https://huggingface.co/datasets/bigcode/humanevalpack/tree/9a41762f73a8cb23bb5811b73d5aab164efcf378/rust)
- BigCode harness at `8fc5bae6479c4fbbb28c3f8b644f6a15b3f3b5bd` and its OctoPack evaluator at `fee8e8d8ff689a4489e153233778dd36f865e7aa`. [HumanEvalFixDocs prompt contract](https://github.com/bigcode-project/bigcode-evaluation-harness/blob/8fc5bae6479c4fbbb28c3f8b644f6a15b3f3b5bd/bigcode_eval/tasks/humanevalpack.py) · [OctoPack metrics](https://huggingface.co/spaces/Muennighoff/code_eval_octopack/tree/fee8e8d8ff689a4489e153233778dd36f865e7aa)
- Multi-SWE-bench at `56ff018c04a38e27ada1e9d0a6d5839a51f88f0d` with the Apache-2.0 harness at `24f493f8a103e72312ded4f6b9c89f081d69cb09`. The dataset card declares CC0 for the dataset publisher's rights. Source project licenses apply to the repository snapshots. [Rust release](https://huggingface.co/datasets/ByteDance-Seed/Multi-SWE-bench/tree/56ff018c04a38e27ada1e9d0a6d5839a51f88f0d/rust) · [Harness revision](https://github.com/multi-swe-bench/multi-swe-bench/tree/24f493f8a103e72312ded4f6b9c89f081d69cb09)
