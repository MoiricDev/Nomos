# X-15 directed graph reachability

X-15 compares an alternating scratch/answer update schedule with synchronous recurrence on directed graphs. See the [campaign protocol](../../research/local-benchmarks/campaign-v1.md) for the fitted arms, registered budgets, and release criteria.

## Graphs and data

Use the pinned Rust 1.100.0 toolchain and offline Cargo lockfile. The trusted `x15-data development OUTPUT` generator writes paired training data, public train and development JSONL, private projection plans, and the split index to a fresh directory. Generation uses fixed disjoint training and development streams. Within each split, separate streams draw graph structure, shuffle vertices independently in each variant, and shuffle public query order.

Each stratum repeats a common 32-root table. One copy contains three repetitions of vertex counts 16 through 24, followed by 16, 18, 20, 22 and 24. A row uses density bin equal to its zero-based position modulo four. The corresponding edge count is the ceiling of 8, 9, 10 or 11 percent of all possible non-loop directed edges. The positive graph has a planted path of the requested length. Its negative partner swaps the destinations of two edges across upstream, downstream and unreachable distractor blocks. Both cases have equal in-degree and out-degree per original vertex and the same number of reciprocated dyads. The topology shift adds two serial fork/join modules and a directed cycle, with simple alternate source-to-target routes through both modules. Plans contain the route witnesses and the shortest-path participation flags.

The generator rejects exact rooted directed-graph duplicates across the projected query sets. The separate `x15-data confirmation KEY_FILE DEV_INDEX OUTPUT` interface consumes the complete train/development split index and a verifier-owned 32-byte key file after release admission. Protect the key file and the plan directory from the fitter and predictor.

## Binaries

- `x15-fit fit TRAIN MODEL` reads a typed configuration and paired training labels. It writes a fresh model artifact and prints separate fit metrics. `x15-fit plan TRAIN ORDER` writes the deterministic root-index order; `x15-fit check` exercises the one-step update, held blocks, and finite-difference gradient checks.
- `x15-predict predict MODEL` loads one immutable artifact and writes a readiness message. It accepts one public JSONL request at a time with an ID and a case containing only the vertex count, directed edge pairs and marked endpoints. It returns one Boolean prediction with the same ID. The ID is the SHA-256 of compact sorted-key public case JSON, prefixed with `opaque-`. The predictor resets graph state each request.
- `development.py` qualifies the frozen public fixture and fits the registered grid in four paired width/rate blocks. Its separate `controls`, `diagnostic` and `summarize` commands select the shared settings, evaluate the fixed-step diagnostics on the existing weights and build the development result. Run it under the bounded CPU worker with the shared offline candidate lifecycle and externally staged release binaries.

The recurrent model projects three node features to width `W` and feeds the previous state, fixed encoding, and directed incoming sum of neighbor encodings plus previous states to an affine–tanh–affine update. Both schedules compute every proposed state coordinate. Alternating steps install scratch on phases one through three and answer on phase four. The target answer block feeds the same affine readout in each recurrent arm. A separate single-forward fit completes one update per example. The split-mix initialization and data-order streams are fixed independently of learning rate and schedule.
