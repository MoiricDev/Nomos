# Seeded object-motion tracker

Build with Rust 1.100.0 and edition 2024 after staging the packages in
`Cargo.lock`.

```sh
cargo +1.100.0 build --release --locked --offline --manifest-path Cargo.toml
target/release/x30-object-motion-tracker INPUT_DIR MANIFEST_SHA256 > predictions.jsonl
```

`INPUT_DIR/clips.json` uses schema `violet-object-motion-input-v1`. Each
`cases` entry supplies `id`, `width`, `height`, `frames`, `rgb_sha256`, and
`seed_ppm`. The ID is a unique `case-NNN`. Its `<id>.rgb` file contains 31
consecutive, row-major 256×144 RGB24 frames. The manifest hash and per-case
RGB hashes are lowercase SHA-256. The seed is the slot-0 box in integer
millionths of the frame dimensions, in left, top, right, bottom order.

The binary writes one JSONL row per case in manifest order. Each row carries
`id`, `rgb_sha256`, and `arms`. The `static`, `anchor`, and `sequential` arm
arrays each contain four boxes or `null` values for slots 0, 10, 20, and 30.
All arms use the supplied seed at slot 0. For estimated boxes, seed edges
are rounded to pixel boundaries before matching, with each side at least one
pixel. Output box edges are clipped to the frame and rounded to millionths.
Invalid metadata or a mismatched input file fails the invocation before it
prints rows.

## Matching rule

- `static` returns the seed at every checkpoint using only its coordinates.
- `anchor` uses the appearance of the seed box to search each checkpoint
  independently. It scans the full frame at scales of 55, 70, 85, 100, 115,
  135, 160, and 190 percent of the seed size, with integer side lengths.
  The center stride is one fifth of the smaller box dimension, rounded down
  and bounded to 1–3 pixels. It retains up to four separated 7×7 sample-grid
  candidates per scale. It refines each candidate on a 9×9 sample grid at
  single-pixel positions within stride plus one pixels, and at the coarse
  scale plus or minus six percentage points, bounded to 50–200 percent.
  Matches need a cost at most 0.40. Ranking adds 0.00015 per percentage
  point from the seed scale. Equal ranks prefer proximity to the seed,
  then proximity to its scale, then topmost and leftmost center, then smaller
  scale.
- `sequential` processes each intermediate frame. It extrapolates from the
  last accepted position using the measured per-slot velocity, capped at
  12 pixels per axis. It searches every pixel around the prediction within
  one fourth of the prior smaller side, bounded to 8–16 pixels, and also
  checks the previous center. A gap of two or three slots adds three pixels
  per additional slot. It evaluates 90, 100, and 110 percent of the prior scale,
  then refines within two pixels and five percentage points of its best match.
  All scales stay within 50–200 percent of the seed scale. The cost is 78
  percent recent accepted appearance and 22 percent seed appearance. Recent
  cost must be at most 0.37 and combined cost at most 0.42. Ranking adds 0.002
  per pixel of Manhattan prediction error and 0.001 per percentage point of
  scale change, with ties resolved by the anchor rule relative to the
  prediction. The selected patch must match back into the last accepted frame
  within a five-pixel search at the prior box size, a cost at most 0.37, and
  Manhattan displacement at most three pixels. When continuation fails, the
  arm may recover from the fixed seed appearance at checkpoints or every
  fourth lost slot if the global search costs at most 0.31. Recovery resets
  velocity. A checkpoint without an accepted or recovered match emits `null`.

The matcher compares evenly spaced box-center samples with edge replication
at the frame boundary. It uses luma `(77R + 150G + 29B) / 256` truncated to an
integer, and chroma channels `R−G` and `B−G`. With reference contrast weight
`w = min(reference luma standard deviation / 18, 1)`, patch cost is the sum of
`0.57w` times one minus luma correlation, `(0.50 − 0.26w)` times the absolute
luma mean difference divided by 255, `0.43` times mean absolute chroma
difference divided by 255, and `0.13` times the luma standard-deviation
difference divided by 64 and capped at one. Undefined correlation is zero.
Both time orientations use the same program and constants with the provided
slot-0 box.
