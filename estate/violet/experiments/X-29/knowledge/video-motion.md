# A temporal input changed the released V-JEPA 2 classifier

Four public Something-Something V2 validation clips were each presented twice to the released V-JEPA 2 video encoder and classification head. The two views used the same source clip and preprocessing. One retained the ordered frames. The control repeated a single frame at every position. An independent reader compared the frozen predictions with the official labels.

With ordered frames, the correct action was first on three of four clips and among the first five on all four. With a single frame repeated, no correct action appeared in the first five. All four source-pixel checksums matched inside their pairs, and the encoder output changed on each pair.

The control removes motion and most frame content together. It establishes sensitivity to these two input conditions on four clips. Broader encoder pretraining exposure is unresolved. [Native video protocol](../video-control/README.md)

The follow-up held the 16 images constant on 12 new clips. The released head got 12/12 of the two-label direction choices on ordered video and reversed its preference on all 12 after exact reversal. With both endpoints held fixed, interior reversal retained just 2/12 original preferences. An untrained signed pixel matcher scored 11/12 ordered choices and retained 2/12 original preferences after interior reversal. This supports a narrowly scoped temporal cue and a cheap control for future grounded video observations. [Same-frame directional result](../video-control/direction-result.md)
