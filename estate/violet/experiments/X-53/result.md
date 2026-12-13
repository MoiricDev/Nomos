# X-53 · BARB and Rohobaum donor replay

Both classes trained on the official SGD Train split in separate Colab L4 sessions. Their checkpoints ran through the Metron replay on Fedora and the G15. BARB learned to recognize some empty service returns. Rohobaum's dialogue-conditioned predictor returned “active” on every Dev case, matching the Train-majority control at both horizons. The pilot is verified. Sealed Test remains unopened.

## Training and handoff

The frozen quota contains 2,804 dialogues from 26 service schemas. It retains all 1,140 rare cases and 64 common cases per service. Each role used a frozen RoBERTa encoder, a 64-dimensional target space, and its own width-192 predictor. Colab CUDA encoded the training data. Adam fitted the predictors for 12 epochs on the CPUs of the same VMs. Both the text and metadata-only arms ended with finite losses and loadable checkpoints. Each session reserved 1 CU, for a cumulative reservation of 3 CU including X-52 against the 200 CU ceiling. The account showed zero active assignments and a zero hourly usage rate after teardown. The reported balance was unchanged at the time of teardown. Settled billing is unverified.

BARB predicts whether a logged service call returned results. Metron validates the observed report against the source trace before releasing the report with the dialogue prefix to Rohobaum. Rohobaum predicts whether the same service's user frame is active. Each branch recorded 738 ordered events over 246 Dev dialogues, with zero missing or mismatched handoffs. All future vectors and labels were withheld from the inference inputs. The replay uses recorded service outcomes and produces advisory forecasts and an audit log.

## Dev results

The frozen Dev challenge deliberately retains rare outcomes and includes 246 dialogues across 17 schemas. There are 138 dialogues from nine schemas seen in Train and 108 from eight unseen schemas. Balanced accuracy gives positive and negative recall equal weight. The majority control always predicts positive, as determined from Train, and scores 50% on each whole-panel balanced accuracy.

| Class and target | Scored / selected | Text balanced accuracy | Metadata balanced accuracy | Text recall on rare class |
| --- | ---: | ---: | ---: | ---: |
| BARB, current call | 246 / 246 | 87.6% | 95.7% | 11 / 14 |
| BARB, third subsequent same-service call | 10 / 246 | 50.0% | 70.8% | 4 / 4 |
| Rohobaum, next same-service user frame | 246 / 246 | 50.0% | 94.6% | 0 / 6 |
| Rohobaum, third subsequent same-service user frame | 204 / 246 | 50.0% | 55.3% | 0 / 127 |

BARB's current-call text forecast reached 235/246 raw accuracy. The metadata arm reached 226/246 and caught all 14 empty returns. The Train-majority control reached 232/246. The paired text-minus-majority raw accuracy difference was +1.2 percentage points, with a 95% dialogue-bootstrap interval from −2.0 to +4.9 points. BARB's third-call text forecast marked all 10 outcomes empty. Rohobaum's persistence control matched the Train-majority control because the last explicit same-service intent was active on all eligible examples. BARB's time-matched persistence control had zero coverage because these anchors were first observed same-service calls. Rohobaum's metadata-only inputs vary only by anchor turn, so that arm can exploit dialogue position. Both roles were right on the first horizon for 229/246 dialogues in the text arm and 211/246 in the metadata arm. The evidence file records confusion counts, precision, recall, macro-F1, seen and unseen schema results, and paired differences.

The small third-call sample limits the BARB long-horizon comparison. The evaluation tests forecast behavior on logged calls and user frames. Free-form response generation, live service actions, and causal world-model rollout remain untested.

## G15 inference

The two arms replayed eight public SGD Train dialogues at batch size one. The full run took 4.63 seconds and used a peak of 1,144,552 KiB host RSS across the sequential processes. The encoding processes loaded the model in 1.19 seconds for BARB and 1.30 seconds for Rohobaum. Their mean per-example encoding times after model load were 129 ms and 119 ms, respectively. Those means include the first forward pass; they cover encoding and local I/O. BARB processed 671 tokens across eight contexts spanning 206–429 characters. Rohobaum processed 594 tokens across eight contexts spanning 182–407 characters. These are replay measurements with a separate encoder load per class. Both used CPU only. Device memory remained at the 1 MiB idle baseline across all 47 samples at 100 ms intervals, and no GPU compute process remained. The G15 smoke verifies execution under the resource ceiling. Its labels provide implementation coverage only.

The [evidence receipt](evidence.json) contains the experiment configuration, source revisions, checksums, and run results. The private runtime artifacts and checkpoints are retained at `/data/violet/x53-runs`.
