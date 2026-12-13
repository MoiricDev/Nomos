# Same-frame directional video comparison

Test whether the released V-JEPA 2 action head can supply a
directional observation to Violet. The prior repeated-frame control
changed frame content together with time. This comparison uses the
same 16 sampled RGB frames for every condition and varies their order.
[Earlier repeated-frame comparison](result.md)

Use the existing pinned local Something-Something V2 archive part,
released annotations mirrored at the recorded revision, and label
order of the official ViT-L/16 action head. The cohort seeks the first
six usable clips for each of “Moving something down” and “Moving
something up” in archive order. Exclude released training IDs and the
four previously studied clips. A clip has at least 16 decoded frames
and at least 12 distinct selected RGB frames. If the pinned part ends
before reaching six per class, accept the lower balanced count of at
least four per class. Assign candidate IDs in a domain-separated
hash order and hold original source IDs and labels outside inference.

| Condition | Source frame indices | Main comparison |
| --- | --- | --- |
| Ordered | 0 through 15 | Original released action label |
| Reversed | 15 through 0 | Synthetic inverse direction |
| Interior reversal | 0, then 14 through 1, then 15 | Retention of the original preference with endpoints fixed |

Every row uses the same checkpoint, exact source samples, spatial
preprocessing, tensor size, execution scope, and four physical CPU
cores. Rotate condition order per source to distribute warm-up.
Archive the frame-index schedule, raw transformed RGB digest, processed
pixel digest, encoder hash, full-head top five, and two raw logits in
class-index order 43 (down), 45 (up). Runtime is measured separately.

Record native top-one and top-five for ordered inputs. For reversed
inputs, the inverse is a synthetic directional reference rather than
a new official annotation. Score two-label preference separately from
the 174-way ranking. The direction screen requires three quarters of
clips to prefer the native direction when ordered and the inverse when
reversed, with a strict majority satisfying both in each original
class. A separate endpoint-fixed screen requires at least three
originally correct two-label preferences lost after interior reversal
and at most one gained. Ties are unresolved. Report directional logit
margin changes even when the preferred class stays the same.

The non-learned control uses signed vertical motion from grayscale
block matches on the same frame sequences. Its exact matching and
abstention rules are frozen before scoring. It reports a direction
or a tie across the two classes, with no access to the source
labels. Full reversal swaps its motion votes by construction.
Compare its ordered predictions and same-endpoint changes with the
two-label readout of the learned head. Only the learned head
produces a ranking across all 174 benchmark classes.
[Signed pixel motion protocol](direction-pixels/README.md)

Freeze every prediction before scoring. Independent replay checks
fixture membership, the raw frame permutations and hashes, and both
screen decisions. This is a component diagnostic on two deliberately
chosen action classes. It does not qualify free-form video answers,
precise action timing, or transfer to unrelated verbs. The endpoint
intervention preserves the first and last frames, while introducing
transitions absent from the original video. A preference change shows
sensitivity to ordered interior content under this intervention.
