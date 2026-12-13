# Finite-pool Rust repair

X-16 measures whether pairwise and nonlinear energy models rank behaviorally correct Rust patches ahead of simpler controls. Each case exposes a typed expression, its source template, 3–6 binary edit choices, and four input/output examples. The checker accepts every assignment that matches the independent oracle on all 81 pairs of inputs in `[-4, 4]`. [Registered procedure](../../research/local-benchmarks/first-comparisons.md) · [Campaign freeze](../../research/local-benchmarks/campaign-v1.md)

## Public projection and training

The ranker reads one JSONL request with `id` and `case` after emitting `{"ready":true}`. A case has a typed `ast`, ordered `choices`, four `public_examples`, and a repeatable `template`. Each bit selects one listed token at its slot index, starting at the left. The response holds the opaque `id` and a `prediction` array ranking the whole pool exactly once.

The public manifest enumerates all masks in ascending order. The common tie key is SHA-256 of the 32 raw bytes of the SHA-256 of canonical case JSON followed by the fixed-width ASCII mask. Canonical JSON sorts keys, uses compact separators and encodes UTF-8. A digest collision breaks by ascending mask. The fixed-order arm uses this key alone. Every other arm first sorts by the number of public examples failed, then its own score, then the tie key.

Each energy model uses the same spins. The smaller UTF-8 spelling gets spin −1, the larger gets +1, with listed order breaking equal spellings. The unary contexts represent slot kind, depth, parent and the public alternatives. Pairwise terms also represent both slot kinds, their nesting relationship and their tree-distance bucket. The nonlinear arm uses the same feature sums as the pairwise arm and a width-16 tanh layer. The frequency and lookup arms use equally weighted passing assignments within each training root and smoothed token counts.

The learned arms minimize conditional set log loss with Adam, 16 epochs, 16 roots per minibatch, and learning rate 0.003. The release pins the order of every root over the five registered seeds. The order key is SHA-256 of `violet/X-16/v1/fit-order`, one NUL byte, an eight-byte little-endian seed and the ASCII opaque case ID. Equal keys break by case ID. Linear weights start at zero. Nonlinear matrices use seeded Xavier initialization with zero biases and a separate deterministic stream. Each fit artifact records the actual order digest.

## Reproduction

Run every command through [the bounded worker](../../workflow/README.md). Place raw releases, dependencies, weights and predictions in a fresh private directory. The development release uses Luna and Terra’s [frozen hand fixtures](../../research/local-development-fixtures/campaign-v1/expected.json) and produces 512 training roots and 128 development roots. Use the verifier’s historical exclusion manifest and its frozen digest. The release receipt binds public projections, separate labels, pool order, exclusions and the cohort.

```sh
workflow/run-cpu --receipt "$archive/release-worker.json" -- \
  cargo +1.100.0 run --offline --locked --release \
  --manifest-path experiments/X-16/Cargo.toml --bin x16-data -- development \
  research/local-development-fixtures/campaign-v1/expected.json "$archive/data" \
  --exclude "$historical_manifest" "$historical_sha256"
workflow/run-cpu --receipt "$archive/public-inspection-worker.json" -- \
  cargo +1.100.0 run --offline --locked --release \
  --manifest-path experiments/X-16/Cargo.toml --bin x16-data -- inspect-public \
  "$archive/data/dev-public.jsonl" "$archive/dev-public-checks.jsonl"
workflow/run-cpu --receipt "$archive/golden-worker.json" -- \
  python3 -B experiments/X-16/replay.py qualify "$archive/data/golden-public.jsonl" \
  "$archive/data/golden-pools.jsonl" "$archive/data/golden-oracle.jsonl" \
  "$archive/golden-checks.jsonl"
```

Stage the Rust manifest, lockfile and the candidate's `src/{main,case,features,model}.rs` files for the isolated build. Stage the locked Cargo dependencies separately. Build `violet-repair-ranker` using `candidate_build.py build`, then run `develop.py fit-rank` with the isolated executable, the pinned development release and `--public-checks "$archive/dev-public-checks.jsonl"`. The fixed and public-example arms receive an empty training artifact. Fitted arms receive only the training projections and their passing assignment sets. The wrapper checks their order against Rust's inspection of the four public examples.

Use `develop.py top` for the balanced 16-root prefix and the remaining 112 roots. It grades the first frozen patch with a five-second compile/test deadline and selects ridge by full development pass@1, breaking ties toward 0.01. Use `develop.py search` on the same partitions and selected fits. Each search submits a fresh request to a model-only sandbox, checks parity with the frozen ranking, then closes the ranker before calling the checker. Its five-second deadline starts at delivery and covers up to eight freshly compiled and tested patches. The receipt records observed work, stopping reason and right-censoring. An unsolved case contributes eight calls and five seconds to the capped means.

Use `develop.py select` to apply the registered gates to the two complete scored partitions. The decision remains subject to independent replay, projection and resource checks. Confirmation uses the separate release verifier's committed key after a development lock.
