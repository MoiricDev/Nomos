# Can planning help a masked editor choose a better repair?

The original latent planner and masked editor missed their standalone
qualification gates. This diagnostic tests whether they still give
each other useful information. It reuses the 123 previously scored
structured edits, the original five fit seeds and the original
behavior checker. It supplies no fresh qualification claim and
retains the original hybrid gate.

Each query gives a visible world and start value, a goal and a
length-two or eight program with two blanks. Each blank allows three
actions, so there are exactly nine legal completions. Generate by
exhaustive lexicographic enumeration with immutable actions fixed.
Give a goal scorer the same world, visible start, goal and public
programs. The scorer has no hidden starting state or source labels.

## Same-input controls and handoff

- The original empirical grammar and confidence-ordered masked editor
  each propose one completion. Keep both standalone rows. Use the
  two proposed programs as a shortlist, remove exact duplicates and
  order by the original completion indices.
- Fit the empirical transition table and latent predictor using the
  original planning configs, including 26 training epochs for the
  latent recipe. Each judges every legal completion in a full-space
  control and the same shared shortlist in a restricted control.
  Query both separately so the shortlist has its actual native cost.
  Select the first maximum predicted goal probability and preserve
  the exact scores.
- Independently score every legal program on the original sealed
  checker. Report the best behavioral score that any selector could
  reach with the two proposed patches, and with all nine. Maximize
  the checked mean over all compatible hidden states within each
  case. This uses one choice per case and therefore preserves the
  information limit on the actual arm.

The candidate processes receive public configuration files in an
offline read-only sandbox. Training and predictions are frozen before
the evaluator reads the sealed answer key. Check complete output
identity, immutable template preservation and shortlist/full score
agreement within 1e-6. The checked result uses the original
partition-by-horizon weighted behavioral success.

Record ordinary success and success under the original one-millisecond
deadline. Add component clocks for each path and time the original
checker separately with rotated arm order. A hybrid pays both
proposers, its own restricted ranker and one verifier. Clocks exclude
training, process or transport overhead, and shortlist construction
outside the native rank call. The deadline is applied to this
component-clock estimate. CPU results make no claim about GPU latency.

The focal comparison is the latent scorer on the shared shortlist.
Require a positive lower paired seed-resampling bound on deadline
success against every standalone and the table on the same shortlist
before considering a fresh trial. A positive diagnostic would still
leave both standalone qualification requirements unmet. Report the
ceiling separately to distinguish lack of good proposals from poor
selection. Use the selected-program record to count cases improved
and worsened relative to grammar.
