# Eight released English–French FLORES devtest sentences

The released SONAR encoder produced eight 1,024-element FP32 sentence representations. Its decoder translated them to French at corpus chrF++ 68.55. The dedicated Marian translator reached 74.48 and scored higher on seven of eight individual sentences. Moving each sentence representation into the preceding row made all eight translation strings follow their moved inputs. This dropped the score against the original fixed row references to 15.69. Restoring the original vectors restored their exact bytes, all eight translation strings and the original score.

| Input and output | Corpus chrF++ | Exact strings |
|---|---:|---:|
| Copy English to English | 100.00 | 8/8 |
| SONAR reconstruct English | 85.18 | 0/8 |
| Copy English to French | 24.14 | 0/8 |
| SONAR translate into French | 68.55 | 0/8 |
| SONAR after shuffling codes | 15.69 | 0/8 |
| SONAR after restoring codes | 68.55 | 0/8 |
| Marian translate into French | 74.48 | 0/8 |

This establishes a causal downstream use of the sentence vector in this frozen decoder. The eight public sentences supply descriptive translation evidence. They cannot distinguish representations learned through different training objectives or determine whether this codec helps Violet plan. The original predictions, original and restored vector digests, per-row metrics and times are bound by the [output manifest](output-manifest.json) and [grade](grade.json). The raw generated strings and tensor artifact remain in the local campaign archive under `/data/violet/x29-runs/sonar/native-v1`.

The [bounded worker](worker.json) used 8,600,662,016 peak bytes with zero swap in 266.69 seconds. Its combined decoder phase includes four eight-sentence decodes; Marian's phase includes one. Their raw times measure different total work. Both systems were constrained to four Torch threads per process. The [protocol and source pins](../../README.md) were frozen at `90b4b4fb79e7752e0792846b8700ba1b441a8910`. [Fabric record](fabric.json)
