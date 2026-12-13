# Composite Rust repair (X-23)

The study asks whether a proposal source that performs poorly alone can repair cases the strongest source misses. Each source gets eight opportunities. The two mixtures use four grammar proposals and four from the other source. Each selector receives the same pool without source labels. Record correct first fixes, cases with any correct proposal, paired rescues and losses, and elapsed time. If six pools contain a valid patch, six first fixes is the best any selector could achieve on those cases.

The [prospective protocol](protocol.json) was frozen by Astra before the new development outcomes. The first 32 cases are drawn from a previously used public X-16 development release. Report their results as exploratory. Independent confirmation uses 88 fresh cases, a committed key and separate Terra custody. Each source and selector receives only its public inputs. Scientific direction, extrapolation to public engineering benchmarks and formal correctness on the 81-input bounded domain are distinct claims.

The first campaign finished with 28 correct first choices out of 32 for grammar plus learned ranking. Neither mixture earned confirmation. [Results, training-data comparison and controls](runs/development-20261119/README.md)

## Development and review

Run campaign commands from the Violet root. Use a private archive on local disk. Stage the development blocks through the bounded worker using the registered X-16 release.

```sh
archive=/data/violet/composite-v1
workflow/run-cpu --receipt "$archive/staging.worker.json" -- \
  experiments/composite/stage-development "$archive" "$release/dev-public.jsonl"
python3 -B experiments/composite/coordinator.py "$archive" status
```

The coordinator registers the public cohort, revision, prediction and expected arms before the scored run. Matched development blocks contain four cases from each slot count (3–6). The independent scorer consumes immutable candidate predictions and emits JSONL with a case ID, a family ID and per-arm measurements. The coordinator reconciles every expected case and arm, delivers the bounded observation to Fabric, obtains a review from Astra, and publishes the decision. Repeating a step reuses identical files. Pending evidence returns exit 2. A conflicting record fails explicitly. All raw prompts, patches, program outputs and hidden evaluator inputs stay in the private archive.

## Experiments that separate explanations

| Mechanism | Observation that can change its role |
| --- | --- |
| Recurrence | Compare graph depths at equal computation. Measure the depth at which extra updates start to help. |
| Energy ranking | Hold each program's pool constant and measure which selector finds its first correct fix. |
| Joint embeddings | Retrieve behavior-preserving rewrites. Check whether a comparator change at equality remains distinguishable. |
| Discrete diffusion | Count cases rescued by new edits at equal proposal counts, stratified by one versus several edit sites. |
| Next-Concept Modeling | Check whether a coarse representation preserves behavior-changing operators after decoding. |
| Continuous latent state | Shuffle or zero the state while holding the number of steps constant. Measure where performance changes. |

The equality of `x > 0` and `0 < x` throughout the input domain supplies a positive control. The pair `x > 0` and `x >= 0` must disagree at zero. Duplicating a behaviorally equivalent proposal cannot increase the cases covered by a pool. A learned semantic representation that merges the second pair calls for investigating its training examples, even if it retrieves equivalent programs accurately. [Violet's research dossier](../../research/local-benchmarks/README.md) · [Einstein's magnet and conductor example](https://www.fourmilab.ch/etexts/einstein/specrel/www/) · [Newton's prism experiment](https://www.newtonproject.ox.ac.uk/view/texts/normalized/NATP00006)

Astra may redirect unspent development work after a complete 16-case block. Each review gives a rival explanation and a prediction that a fresh experiment can distinguish. When learning is implicated, first check whether the candidate can fit a tiny labeled subset. Compare diverse and original sets of 512 examples with the same optimizer and training budget only after establishing enough selection headroom. A new hypothesis after confirmation starts gets a separate revision. [Training recipe](https://karpathy.github.io/2019/04/25/recipe/) · [LeCun's architecture proposal](https://openreview.net/pdf?id=BZ5a1r-kVsf)

## Campaign entry points

1. Qualify the signed isolated Fabric deployment. Run `coordinator.py ARCHIVE begin` to durably register the prediction. Run `qualification/check-semantics OUTPUT` through the worker. Pass the five check results (cohort, fabric, luna, semantics, verifier) to `coordinator.py ARCHIVE qualify CHECKS.json`. Each entry has a terminal `status`, a public `finding`, and the path to the evidence `artifact`. [Fabric reporter](fabric/README.md)
2. Use `coordinator.py ARCHIVE register dev-01 PROTOCOL_COMMIT ARM ...` to pin all expected arms and the public cohort. Repeat for `dev-02` after the first review. [Proposal setup and isolated runner](proposals/README.md) · [Luna Low and Astra adapters](providers/README.md)
3. As the last step of each paired block, run `close-block ARCHIVE STAGE VERIFIER PRIVATE_ORACLE FROZEN_STREAM ...`. Supply the Rust grading binary, the Terra-owned oracle, candidate JSONL streams and the Luna stream. Create the Luna evidence with the provider runner’s offline `luna-manifest create` command, naming its verified manifest `STAGE.verified.json` and its provenance `STAGE.adapter-provenance.json` alongside the Luna stream. The closer reconciles exact case/arm membership, grades all completed attempts under the bounded worker, checks the Fabric record and invokes Astra. It retains a stable decision after restart. The second development review also applies the nomination gate. An outstanding stream or projection returns pending. [Independent grading and holdout custody](grading/README.md)
4. When a composite earns nomination, bind every artifact in the candidate, controls and exclusion manifest with `freeze-confirmation`. Terra generates and independently audits the 88-case private release, then supplies only its public projection to candidates. After bounded grading, use Terra’s independent `custody/verify-outcome confirmation` entry point to write `ARCHIVE/custody/bounded-independent-outcome.json`, then repeat `close-block`. Report local and Luna comparisons separately on each benchmark. Require an upstream-native input/output contract for transfer. A typed expression mask cannot represent an arbitrary Rust function body or repository diff without a separately qualified adapter. [Transfer graders and compatibility checks](transfer/README.md)
5. Use `report-workers ARCHIVE` after each batch to export terminal worker status, source revision, costs and artifact identity. `workflow/report-run RECEIPT --study STUDY --run-id ID --campaign-dir ARCHIVE` exports one terminal receipt directly. The isolated deployment uses its own stores. The existing Violet reporting command continues to support its configured endpoint.

For the two registered development follow-ups, use `review-followups ARCHIVE --register` before examining attribution or refit results. Supply `review-followups ARCHIVE MEASUREMENTS.json` with numeric `counts` and named artifact paths under `artifacts` for `source-attribution` and `selector-data`. The command projects each observation and requests one joint Astra review.

The signed package, model checkpoint, training corpus and transfer test material stay outside version control. The receipts record the source digests and effective device limits. A syntax error, timeout or unavailable backend remains visible in the ledger. Provider time and local processing time have distinct measurement boundaries.
