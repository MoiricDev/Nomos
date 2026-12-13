# X-06 fitted trajectory controls

Build the Rust 1.100.0 executable with `cargo build --locked --release --bin fitted`.
It reads one JSON object from standard input and writes one JSON object to
standard output.

```json
{
  "training": [{"actions":["raise","take"],"observations":[2,3,2]}],
  "probes": [{"actions":["reverse"],"observations":[1,1]}],
  "queries": [{
    "id":"query-id",
    "prefix":{"actions":["take","raise","reverse"],"observations":[2,1,2,2]},
    "options":[{
      "id":"option-id",
      "actions":["raise","reverse","take"],
      "observations":[2,1,1,0]
    }]
  }]
}
```

The action alphabet is `raise`, `reverse`, and `take`.
Each trace gives the initial observation followed by one observation per
action, using categorical levels 0 through 3. The options for a query
share a future action word and begin at the prefix endpoint. The fields
`training` and `probes` contain independent reset traces with duplicate
rows retained. The executable uses visible levels as categorical values
and each action as a distinct input symbol.

The output has a `rows` array in query order and a `metadata` object with
fit settings, sample sizes, and model selection scores. Each row has
`id`, `edge`, `n_gram`, and `hidden_markov`. Each control returns its
chosen opaque option ID, or JSON `null` for an empty option list. All three
maximize the log probability of the complete option observation
sequence given its actions and the observed prefix. The first option in
input order wins an exact numerical tie.

## Estimation

- **One-edge marginal.** Count next observations by current observation
  and action. Smooth with one pseudo-observation distributed uniformly
  over the four outcomes. Multiply the resulting conditional probabilities
  along a proposed future.
- **History marginal.** Extend the same estimator to suffixes containing
  one through three previous observed edges. Smooth the histogram at
  each depth with pseudo-counts proportional to the shorter-context
  distribution. An unseen context uses that shorter-context distribution.
  Search depths 1, 2, and 3 and total backoff strengths 0.5, 2, 8, and 32.
  Both marginal controls add each anonymous probe with weight four after
  selection and add each pooled training trace with weight one.
- **Action-conditioned hidden Markov model.** Learn a reset distribution
  over latent labels for each initial observation, and a joint next
  observation and next latent label distribution for each current
  observation, current label, and action. Search 2, 4, 6, and 8 labels per
  observation with three deterministic asymmetric starts each. Use 64
  scaled forward-backward EM steps per start. Reset rows receive a
  uniform prior of total mass 0.5. Joint transition rows receive a total
  prior mass of 0.75 distributed across observations by the fitted edge
  marginal and uniformly across next labels. Seed values and
  initialization are fixed in the source. Refit the selected model for
  32 further steps on all pooled training traces. With a nonempty probe
  panel, use 12 more EM steps on the short reset traces with the
  pooled model supplying a prior mass of 16 per reset or transition row.
  This updates supported probabilities while retaining information from
  the pooled fit. Filter through the complete observed prefix to form the
  current latent posterior. Roll each option forward from a copy of that
  posterior, accumulating the log of each forward normalization scale.

Both selection searches use the same training-only validation split.
For the longest training action words, encode `raise`, `reverse`, and
`take` as base-three digits 0, 1, and 2. Hold out all reset traces with a
word code congruent to 1 modulo 5. Maximize the weighted conditional
log likelihood of the final two transitions or all available transitions
for shorter traces. Include earlier observations as conditioning context.
If such a split leaves either side without transitions, use the pooled
training likelihood over the same tail and report the fallback.
No evaluation query or anonymous probe participates in model selection.

The likelihood calculation compresses identical traces into count-weighted
rows. The input permits at most 128 MiB of JSON, 4,096 training rows,
96 probes, 100,000 queries, and 27 options per query. Training and prefix
traces have at most four actions, probes at most two, and options at most
three. The 48 observed edge kernels have at most 8 × 8 entries each.
The fitted controls use a single process and have no external state.
