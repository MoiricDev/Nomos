# Evidence-bound world state

A video adapter can present what it saw and suggest what it means. A proposal always cites one or more earlier observations. Only a separately trusted verifier can admit a proposal or supersede a verified predecessor. Corrections keep the same binding, scope, verifier and source set, cite a later evidence interval, and preserve effective-time order. Competing admissible values remain visible as a conflict. A cited null value records uncertainty or a retraction. All prior events remain replayable.

Rust owns the reducer and the bounded, typed read interface. It has no filesystem or process access. The shell persists the ordered events and their verified hash chain in one SQLite transaction. It syncs content-addressed source windows before referencing them. Reopening the database verifies referenced bytes, event order, complete window membership, and the saved terminal digest. Query time denotes effective time in the knowledge already admitted. Use an earlier event prefix to reproduce what Violet knew then.

## Media adapter interface

Each database represents a single chronological episode or arm. Ingest UTF-8 JSON Lines with `source`, `start_ms`, `end_ms`, `observations` and `proposals`. Begin at zero. Each subsequent start equals the preceding end. Use the source identifier in the independently pinned media manifest. Each observation has `modality` and `text` (string or null). Each proposal has `entity`, `predicate`, `value`, `scope`, and optional `evidence` (zero-based indices into the same window). A proposal can be `observed`, `explanation`, `assumption`, or `hypothesis`. An omitted evidence list cites all window observations.

```sh
python3 -B experiments/X-30/state/journal.py ingest DB VIOLET_WORLD < windows.jsonl
python3 -B experiments/X-30/state/journal.py export DB VIOLET_WORLD
python3 -B experiments/X-30/state/journal.py query DB VIOLET_WORLD < queries.jsonl
```

Ingest acknowledges each window after the submitted batch commits. Use one window per call when downstream predictions must run before the next window is available. Repeating identical input returns the original evidence IDs. For independent checks, the trusted host uses `append` with review events matching the Rust contract. An adapter submits only observations and proposals through `ingest`. A query identifies the entity, predicate, scope, effective time and serialized result byte budget. The result returns `known`, `unknown`, `conflict`, or `out_of_budget`, including the support that fit. A result never spends the budget on a value without its supporting review and observation IDs.

## Paired correction comparison

The sealed runner compares the indexed state against a flat guarded journal scan at the same admission, chronology and conflict semantics. This isolates the read representation. The historical X-29 guarded timestamp implementation remains a descriptive third arm. Its timestamp selection and reduced correction envelope can produce different answers and do not isolate indexing. The 4 KiB cap covers the entire encoded evidence packet available to all arms and the encoded returned view. It does not estimate physical I/O.

Each case emits a before, after, and removed-evidence view, rejected delta event IDs, and a comparison between uninterrupted and fresh-process snapshots and outcomes. The frozen oracle, not the candidate, determines which removals were supposed to affect an answer. The host integration proof separately exercises persisted SQLite reopen, replay, idempotency, correction, invalid evidence and tampering. The plan only promotes the indexed route if it passes the preregistered pair gain over the matched guarded scan.

```sh
python3 -B experiments/X-30/state/check-journal.py VIOLET_WORLD
python3 -B experiments/X-30/state/run-corrections.py VIOLET_WORLD X29_H3 FROZEN_INPUT NEW_PREDICTIONS
```
