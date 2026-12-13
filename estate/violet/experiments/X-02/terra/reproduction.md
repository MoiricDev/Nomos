# Reproduce the independent pilot audit

From the root of a clean Violet checkout, generate the latch corpus and its byte-for-byte repeat, run both retrieval arms for each question set, then invoke Terra’s separately written verifier. The v1 scores are a diagnostic. The v2 scores use the strict witness rule. Each retrieval mode extracts the exact `dc24b62` SQLite snapshot from Git. The two retrieval processes receive question and corpus inputs. Their scorer receives the answer key after both processes have exited.

```bash
root=$PWD
out=$(mktemp -d)
"$root/workflow/run-cpu" --receipt "$out/replay-worker.json" -- bash -eu -c '
    root=$1
    out=$2
    cd "$root/experiments/X-02"
    cargo fmt --check
    cargo test --locked --offline
    cargo run --locked --offline -- "$out/corpus"
    cargo run --locked --offline -- "$out/repeat"
    cd "$root"
    python3 -m unittest discover -s experiments/X-14 -p test_score.py -v
    experiments/X-14/run-pilot development "$out/dev"
    experiments/X-14/run-pilot held-out "$out/held"
    experiments/X-14/run-pilot validation "$out/validation"
    python3 experiments/X-02/terra/independent-audit.py "$out" \
        --validation-output "$out/validation"
' bash "$root" "$out"
```

The implementation tests cover the fixed latch semantics and rejection of cross-split equivalent programs. The independent checker reconstructs the evaluator and candidate outputs, checks repeat bytes, and validates imported answer facts, cited prerequisite paths and retrieval budgets. See the scope and historical run identities in the [latch verification](verification.md) and [retrieval verification](../../X-14/validation/sealed/verification.md).

This command passed from a clean detached checkout of `16f317bd76dbeaf5a35aebef3a66b0ee7d5572cc`. The four generated corpus files matched their committed hashes, and the strict v2 score matched apart from timings. [Clean replay worker receipt](../runs/latch-v1/clean-replay-worker.json)
