# Native specialist replay

X-29 replayed task-specific local weights with the frozen X-25 and X-27
interfaces. The model workers ran inside offline namespaces from separate
candidate and grader projections. A shared queue serialized the CPU workers.
The replay cohorts and the additional official cases are public, with unknown training exposure. Measurements
apply to these releases, tasks and settings.

| Specialist | Task and result | Interpretation |
| --- | --- | --- |
| NCM XSum | The released generator and tokenizer scored 38.44 ROUGE-L F1 over eight articles, compared with 13.69 for the visible lead. Restoring the edited decoder recovered all original output. | The archived source audit found unsupported detail in each of the eight model summaries. Reference overlap and factual support remain separate checks. |
| NCM TinyStories | On eight unconditional seeds, the first learned-head edit changed 615/1,024 raw decoder IDs and the last-head edit changed 11/1,024. Restoration reproduced the original code and text output. | Early code edits propagated through later scales on these seeds. The experiment measured output sensitivity. |
| NCM WMT14 | The released CFG0 scored 10.97 BLEU and 39.89 chrF on eight official translations. CFG1 scored 13.90 BLEU and 44.13 chrF. | Both arms used the same weights and source-only inputs. Guidance changed all eight texts and 249/512 raw decoder positions. The eight-item slice measures local behavior. |
| NCM LM1B Small | Across one draw for each of five published seeds, mean GPT-2 Large generation perplexity was 76.10 with release penalties and 70.49 without them. Mean raw-token entropy was 4.2564 and 4.1406. | Removing penalties changed 74/640 raw decoder positions after the display cutoff and lowered raw-stream perplexity on three seeds. |
| NCM LM1B Medium | Across the same five seeds, mean generation perplexity was 93.90 with release penalties and 66.61 with penalties disabled. Mean raw-token entropy was 4.3038 and 4.2284. | All five raw-stream perplexities fell. The edit changed 57/640 raw positions after the display cutoff. |
| NCM LM1B Large | Across the same five seeds, mean generation perplexity was 91.85 with release penalties and 79.63 with penalties disabled. Mean raw-token entropy was 4.3977 and 4.2876. | All five raw-stream perplexities fell. The edit changed 52/640 raw positions after the display cutoff. |
| LeWM PushT | The independent reader scored 24/24 lower horizon-two errors than persistence, with mean squared errors 0.004446 and 0.040682. Its closest predicted alternative selected the logged plan on 2/24 queries. | Predicting the factual future in encoder space and choosing actions are separate capabilities. The clips come from the released training corpus. |
| CRAM graph coloring | The independent reader found that the released coupling ranked 32/32 valid supplied colorings ahead of the matched foil. Zeroing retained 23/32, including 10/16 on the second public block. Restoration recovered all 32. | The model ranks supplied alternatives. |
| EBR graph coloring | The independent reader found valid colorings on 4/4 boards at each measured descent depth and 0/4 after zeroing the energy projection. | The four-board structural check permits any color permutation. Exact reference replay asks for the published assignment. |
| TRM PPBench | Four puzzles went from 0/4 exact at the first external refinement step to 4/4 at step four. Half-dosing or zeroing the selected attention projection returned 0/4 at step four. The first-board restoration exactly recovered the original logits. | This is the published PPBench fit. The [ARC-AGI-2 releases](arc-releases.md) use different checkpoint-specific puzzle tables. |
| GPT-2 and Mamba | Fresh shard-one outputs matched all frozen token and projection digests. Prefix and intact/rotated suffix likelihoods matched exactly at recorded precision. Both gave the intact context higher suffix likelihood on all four cases. | The eight-case archive also retains both directions of the same-norm intervention comparison. The fresh run covers four shared byte strings. |
| Coconut and CODI | Fresh exact-answer scoring of the archived cohorts gave Coconut 48/48 for native, zeroed and shifted latent feedback and direct decoding. CODI scored 20/48 native, 12/48 with feedback zeroed, and 3/48 with feedback shifted. | Fresh Coconut repeated 48/48 in all arms. A bounded native CODI run reproduced the first archived case’s tokens and answer in all three arms and scored 0/1 in each. |
| Qwen WSP | The native runs exercised the original, targeted, norm-matched sham and restored checkpoints. Independent operator scoring returned 22/30 for all four. Fresh upstream Rust tests passed 22/30 for the original, target and sham. Reversing 895 edited BF16 words restored the checkpoint digest, logits and chosen operators. | A near-orthogonal matched edit and byte-exact restoration isolate the observed operator changes. The targeted edit's paired changes cancel on this public panel. |
| Text8 Edit Flow | Exact top-one recovery was 11/18 for the released EMA, 4/18 for the training bigram, and 5/18 after swapping insertion and deletion rate rows. Restored parameters reproduced the original outputs bit for bit. | Length-changing recovery fell after the swap, while substitution recovery stayed at 5/6. The panel contains one synthetic corruption per case. |
| Open-dCoder operator selection | Fresh Rust tests passed 24/30 with the real suffix and 23/30 with the neutral suffix. Four tests passed only with the real suffix and three only with the neutral suffix. | Zeroing the selected projection left 24/30 passes with the real suffix and 16/30 with the neutral suffix. The restoration returned the original logits and 24/30 passes. |
| Rust function generation | Fresh native tests of archived outputs passed 0/8 for both Qwen and Open-dCoder under the frozen body interface. Qwen passed 2/8 when its same emitted text was compiled as a full function. | The follow-up shows sensitivity to the response interface and retains its post hoc scope. |

The official LM1B shard uses BERT `[CLS]` as EOS and cuts its displayed string
at the first EOS. Every LM1B stream across Small, Medium and Large starts with
that token, yielding 30 empty displayed strings across the two arms. The official FLM
scorer decodes the full raw IDs with special tokens before scoring with GPT-2
Large. The paired effects above describe that raw stream. The [signed
display readback](fabric-publication.json) binds this check to the six sets
of frozen predictions.

LM1B Small, Medium and Large used 97.07 million, 316.52 million and
724.80 million generator parameters, respectively. They shared the
111.40 million parameter VQ-VAE. Maximum inference worker peaks by size
were 2.98 GB, 6.66 GB and 9.69 GB. All stayed within the 16 GB cap.

The [module evidence](model-evidence.json) lists release files, stored tensor
counts, named matrix digests, fresh outputs and score artifacts. The
[attempt receipts](attempts.json) give the immutable worker source revisions,
dataset and grader bindings, wall times, cgroup peaks and Fabric readback. The [signed module receipts](fabric-publication.json) bind each complete record to its canonical Fabric query.
Stored entries can include buffers or tied storage. Worker peaks include model
loading, inference, subprocesses and file cache within the worker cgroup.
The serial runs used the host’s existing cache state.
The numerical score artifacts retain the denominator and replay scope. The [official NCM protocol](official/protocol.md) fixes the WMT14 projection and shared LM1B seed settings.

## Reproduction

Use the [frozen protocol](protocol.md), [native launcher](run-native) and
[score launcher](run-score) from this source tree. Rust uses the pinned 1.100.0
compiler. The host stages public releases in `/data/violet/public-models`.
The job commands in terminal receipts identify the exact projections and
checkpoints. Raw weights, candidate outputs and reference data are kept in the
local archive. The shared X-29 worker lock serializes these commands with the other lanes.

```sh
experiments/X-29/specialists/run-native pusht
experiments/X-29/specialists/run-native pusht-encode
experiments/X-29/specialists/run-native xsum
experiments/X-29/specialists/run-score xsum
```

Set `VIOLET_X29_SPECIALISTS_ARCHIVE` to a fresh private directory when
repeating the commands. The sequence scorer's first staging attempt
omitted the published corpus asset and its retry used the original verified
archive. The latent scorer's first attempt omitted the PushT case projection
from its grading stage. The eight-case fresh CODI timeout setup was stopped
after discovery of the original 317-second wall time. Those terminal
attempts are retained with their resource costs and Fabric readback.
