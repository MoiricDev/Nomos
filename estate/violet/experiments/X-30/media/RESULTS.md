# X-30 audiovisual qualification

This qualification used a synthetic clip. At the time of this run, the source check had found creator references and enrollment stood at zero. X-31 subsequently enrolled and scored complete audiovisual copies of all three creator films. [Historical episode roster](availability.json) · [Full creator film evidence](../disposition.md#full-creator-films)

## 35-second synthetic clip

| Stage | Observed |
| --- | --- |
| Chronological projection | 2/2 windows through 35 seconds. Four contact samples per window, two native clips, four bounded audio chunks. |
| Speech | 2/4 chunks decoded. The two silent chunks returned nonfinite embeddings and were unavailable. The first speech chunk preserved spatial color associations while misnaming the shapes. The tail speech was mistranscribed. |
| Still vision | 2/2 reports returned. The first named two colors without their positions. The tail described the contact sheet format. |
| Native temporal features | Both of two same-frame reversals changed features. The pooled forward/reverse cosine similarities were 0.999331 and 0.998518. This establishes representation sensitivity on these clips. |
| Text-to-state bridge | One of four reports yielded two provisional color bindings, all in the first window. Two reports yielded abstentions and one output was invalid. No learned binding was reviewed or accepted. |
| Independent RGB control | 8/8 contacts yielded a unanimous dominant hue per side within each window. The Rust journal returned known left red at 30 seconds and known left green at 35 seconds. Right remained blue. |
| Rendered state | Two independently invoked SmolVLM reads of draft-state SVG projections returned descriptions of their structure. Neither stated the held green revision. |
| Earlier-audio shift | One of three planned question pairs had the necessary reports for a paired output. Holding the vision report fixed and changing audio did not change that pair’s incorrect answer. |

The final color revision was recovered by a bounded pixel algorithm and independently admitted to the typed state. The general-purpose learned adapters missed it. The distinction isolates a perception and translation bottleneck on this simple fixture. The native reversal metric has no semantic interpretation and the audio-shift control has only one eligible pair.

Run receipts are named `media-native-qualification-02`, `media-extraction-qualification-03`, `media-pixel-control-01`, `media-audio-shift-01`, and `media-state-qualification-03`. No full episode or held answer text is included in the versioned evidence.

## Matched answer arms

| Arm | Structured outputs | Correct answers | Correct with matching timestamp |
| --- | ---: | ---: | ---: |
| Prior | 3/3 | 1/3 | 0/3 |
| Timecoded transcript | 3/3 | 2/3 | 0/3 |
| Flat speech and vision | 3/3 | 2/3 | 0/3 |
| Typed provisional state | 3/3 | 2/3 | 0/3 |
| Typed state and SVG readback | 3/3 | 2/3 | 0/3 |

All 15 structured answers omitted citations. The four source-bearing arms recovered the same two initial colors. Every arm missed the final green revision. No transfer items were enrolled for this calibration. The three color questions and their deterministic answer aliases measure fixture behavior and provide no estimate of public-video comprehension.

The candidate batch in `media-state-qualification-03` completed inference, sealed the candidate outputs and generated a timeline. Its enclosing command exited with an error because the subsequent grade step referenced an unavailable key file. The separate `media-timeline-score-02` attempt passed using the sealed candidates and fixture key. The final `score-03.json` SHA-256 is `f41c032a44ab3743e90da865cc49dc98d523874f6f5c848a17fb231b19dbc88e`.
