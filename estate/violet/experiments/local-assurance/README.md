# Bounded correctness of the integer streak reference

For every sequence of zero to three signed 64-bit values and every unsigned 64-bit threshold, the reference returns the longest contiguous segment whose adjacent differences are within that threshold. The proof harness imports the exact Rust function used by the offline benchmark. Its specification computes differences independently in signed 128-bit arithmetic and enumerates the possible segment shapes for these lengths. [Harness](streak.rs) · [Reference](../local-benchmarks/tasks/rust-streak/reference.rs)

Use a working Kani 0.68.0 installation with its matching nightly and CBMC 6.11.0. From the repo root, copy the two files at a single revision into fresh local scratch so Kani can create its intermediates there.

```sh
work=$(mktemp -d /data/violet/kani-streak.XXXXXXXX)
git archive HEAD experiments/local-assurance/streak.rs experiments/local-benchmarks/tasks/rust-streak/reference.rs | tar -x -C "$work"
workflow/run-cpu --receipt "$work/worker.json" -- kani "$work/experiments/local-assurance/streak.rs" \
    --harness streak_matches_bounded_specification --output-format terse
```

The executable reference uses stable Rust 1.100.0. Kani uses its own pinned compiler to check the same source. The result covers the stated length and integer domains. [Executed verification](runs/streak-triples/result.json)
