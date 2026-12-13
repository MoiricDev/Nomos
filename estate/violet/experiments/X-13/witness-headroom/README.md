# X-13 witness headroom development screen

Replay a two-call finite repair protocol on public X-18 development
roots. This screen quantifies how much information a first counterexample
provides and how far a minimax selector can improve over prior ordering.
All results describe hypothetical targets within this development
roster. They leave X-13's dependency, checker qualification, authority,
independent verification, and held promotion requirements in place.

## Frozen inputs

Use just the following members of the local X-18 evidence archive.

| Archive member | Rows | SHA-256 |
| --- | ---: | --- |
| `custody/train.jsonl` | 384 | `1e71b29118e6f988c60ddd31d5366ecf2a87ae1bb7b19186c45fda823509e68e` |
| `custody/dev.jsonl` | 48 | `745a1fa3b51c92b08d3ea3ff8bbaefd5b784b5acd0ea47d387717b58950ec6aa` |

Train rows contain an opaque ID, nine immutable integer coefficients,
six observed `[x, y, expected]` triples, and the four training edit slots.
Dev rows omit the slots. The CLI checks the exact byte digests and row
counts before fitting or replay. The archive's sampled development
targets and X-18 test rows are outside this screen.

## Decision rules

Reproduce the [X-18 grammar and prior](../../X-18/edits/src/main.rs). Its
32 slot vectors choose one of four comparison operators and three
independent add or subtract operators. Evaluate each on the 81 input
pairs in `[-4,4]²`. Assert distinct behavior over this domain. Form the
public-compatible roster by exact agreement with all six observed
results, and use every roster entry once as a hypothetical truth at
each ambiguous root. Roots with one compatible patch count toward the
development total and are outside the ambiguous-root endpoints.

The prior uses the training-only predicate histogram and one signed
histogram for each arithmetic slot, conditioned on whether the
corresponding immutable coefficient is negative. Initialize every
histogram cell to one. Rank patches by descending product of the four
corresponding counts and then ascending slot vector.

On a call, the hypothetical checker either proves full-grid equality
or returns the lexicographically first differing input `(x,y)` and
the hypothetical truth's signed 32-bit output at that input. Witness
pruning keeps exactly the candidates that would return that same
first-witness reply for the called patch. This uses both the witness
value and the agreement implied at all earlier inputs.

| Arm | Proposal | Feedback update |
| --- | --- | --- |
| `fixed_prior` | Highest-ranked public-compatible patch | No calls |
| `prior_witness` | Highest-ranked remaining patch | Exact witness pruning |
| `minimax_witness` | Minimum worst-case reply group size | Exact witness pruning |
| `minimax_verdict_only` | Same minimax rule applied to its remaining patches | Remove only the rejected patch |

The minimax rule groups the current candidate roster by the actual full
reply each possible truth would yield for a proposed patch. Choose the
proposal whose largest group is smallest. Include the reachable proof
group and break ties by prior rank. Both minimax arms recompute these
groups from their own current roster on each call. The verdict-only
arm uses the same planning rule and drops the witness payload when
applying an actual rejection.

A proof stops the replay and counts as certified completion. Each
feedback arm otherwise continues through two calls, even if pruning
produces a singleton after the first call. If the budget ends without
a proof, return the highest-ranked remaining patch. That selection
can match the hypothetical truth and has no proof receipt.

## Command and output

From the workspace root, stage the two allowed members and run the
locked Rust 1.100.0 tool on the bounded single-core worker.

```sh
set -eu
archive=/data/violet/x18-edits/evidence.tar.gz
stage=$(mktemp -d /data/violet/x13-witness-screen.XXXXXXXX)
tar -xOzf "$archive" -- custody/train.jsonl > "$stage/train.jsonl"
tar -xOzf "$archive" -- custody/dev.jsonl > "$stage/dev.jsonl"
manifest=experiments/X-13/witness-headroom/Cargo.toml
workflow/run-cpu --physical-cores 1 --receipt "$stage/test.worker.json" -- \
  cargo +1.100.0 test --locked --offline --manifest-path "$manifest" \
  --target-dir "$stage/target"
workflow/run-cpu --physical-cores 1 --receipt "$stage/build.worker.json" -- \
  cargo +1.100.0 build --locked --offline --release --manifest-path "$manifest" \
  --target-dir "$stage/target"
workflow/run-cpu --physical-cores 1 --receipt "$stage/replay.worker.json" -- \
  "$stage/target/release/violet-x13-witness-headroom" \
  "$stage/train.jsonl" "$stage/dev.jsonl" > "$stage/report.json"
```

The JSON report contains exact counts for each ambiguous root, for each
ambiguity size `k`, and over all ambiguous roots combined. For each arm
it reports hypothetical truths enumerated, truths selected, proofs
obtained, and total oracle calls. Its `by_calls` array gives counts
stratified by realized call counts zero, one, and two. These counts
use the same roster for all arms and retain the distinction between
correct post-budget guesses and proofs. The pooled rate weights a root
by its number of compatible patches. The per-root counts also permit
equal-root averages. The report omits per-truth rows and witness traces.

Interpret a saturated control, a tie with conventional witness search,
or a gain that persists under verdict-only feedback before investing
in a held integration. A later held pair requires independently frozen
guard families and checker, freshly specified interfaces, evidence
binding, and measured integration and verification costs. A gain on
this development census provides local call headroom only.
