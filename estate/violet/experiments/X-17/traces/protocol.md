# X-17 · Paired embeddings for finite Rust behavior

The comparison asks whether a code encoder trained to predict an embedded execution trace transfers to unseen Rust program families better than an encoder trained to reconstruct the same numeric trace. It is a local paired-view experiment inspired by joint embedding prediction. The held decision is choosing a meaning-preserving implementation from two candidates, with correctness checked over the declared finite input domain.

## Fixture and custody

Generate 32 roots in each of 16 guard-slope families using fixture seed `x17-guarded-rust-v1`. The domain is every ordered pair from `[-4,4]²`. Eight families are training, two development and six held. Each root has an anchor, an equivalent rewrite with branch reversal and expression rewrites, and an otherwise close implementation with the inclusive comparison toggled. Equivalent means equal outcomes throughout this finite domain. It does not imply equivalence over arbitrary Rust inputs. The held relation is intentionally difficult for a lexical metric because the incorrect competitor keeps most of the anchor's syntax.

The independent custodian compiles the generated sources and checks all 81 outcomes against a separate interpretation of the generator parameters. It rejects any overlap in source or entire semantic signatures between roots and any root without an executable near-miss witness. Only training rows, with a vector of 16 outputs on the fixed `[-3,-1,1,3]²` grid, enter fitting. The scored candidate receives opaque IDs and source only, with neither groups nor correctness labels. Freeze both routes' weights before held inference and output embeddings before opening the scorer. Development is a diagnostic slice and does not select parameters.

## Matched routes

Both arms use signed hashed ASCII token unigrams and adjacent bigrams with a 96-coordinate input, then a shared architecture with layers 96→24→16 and tanh activations. The source embedding is the 16-dimensional second layer output. Both train on precisely the same 16 probe values, scaled by `v/(8+|v|)`. Each arm has 3,000 active parameters, including the same nonlinear 16→16 head. The paired arm applies the head to the trace. The reconstruction arm applies it to the code. Inference uses only the source encoder.

Both arms optimize the same positive-pair squared error plus a cross-entropy row loss over in-batch negative squared distances divided by `16 × 0.2`. When two training probes have identical traces they are joint positives with equal target weight. Both add the same soft variance floor on the source embedding. Each arm uses Adam at 0.003, batch size 32, 36 epochs and seeds 11, 23 and 47 with paired initialization and data order. The training record includes the covariance trace, participation rank and exact unique code and target vectors.

## Evaluation

Use each frozen code embedding to rank two candidate implementations by squared distance to the anchor. Break no ties. An equivalent ranked strictly first is a verified selection. Near-first is a wrong selection. Source token multiset Dice and 16 direct executable probes are separate baselines. On the direct probe path, equal signatures abstain. The full 81-input oracle is the evaluation ceiling.

Report all roots and seeds, paired differences by family, one-vs-multiple unseen witnesses, and cases where the 16 direct probes cannot separate behaviors. The family-weighted promotion condition is at least five percentage points higher strict verified selection than the matched reconstruction baseline, a positive one-sided 95% paired family bootstrap lower bound, using 20,000 resamples of the six held families and seed 41290 and no new false selections on the sparse-collision stratum. Both learned views must have finite positive variance and participation rank at least two. Use source and sparse execution as descriptive capability and information controls. Do not infer native Rust repair or arbitrary-code equivalence outside this study.
