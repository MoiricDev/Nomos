# Independent hand derivation: binary latch world

State is `(visible, latch)` with each component in `{0,1}`. `arm` sets latch to 1; `clear` sets it to 0; `pulse` flips visible exactly when the pre-action latch is 1, and then sets latch to 0. Each observation is the post-action visible bit. This table enumerates all 4 × 3 transitions; `next` is evaluator-only truth.

| Initial | Action | Next | Observation |
|---|---|---|---|
| (0,0) | arm | (0,1) | 0 |
| (0,0) | clear | (0,0) | 0 |
| (0,0) | pulse | (0,0) | 0 |
| (0,1) | arm | (0,1) | 0 |
| (0,1) | clear | (0,0) | 0 |
| (0,1) | pulse | (1,0) | 1 |
| (1,0) | arm | (1,1) | 1 |
| (1,0) | clear | (1,0) | 1 |
| (1,0) | pulse | (1,0) | 1 |
| (1,1) | arm | (1,1) | 1 |
| (1,1) | clear | (1,0) | 1 |
| (1,1) | pulse | (0,0) | 0 |

Independent multistep replay, starting at `(0,0)`:

| Step | Action | Post-action state | Observation |
|---|---|---|---|
| 1 | arm | (0,1) | 0 |
| 2 | arm | (0,1) | 0 |
| 3 | pulse | (1,0) | 1 |
| 4 | pulse | (1,0) | 1 |
| 5 | arm | (1,1) | 1 |
| 6 | clear | (1,0) | 1 |
| 7 | pulse | (1,0) | 1 |
| 8 | arm | (1,1) | 1 |
| 9 | pulse | (0,0) | 0 |

At steps 1 and 3 the visible outcomes differ, but more importantly steps 4 and 5 both observe 1 while the hidden latch differs; the subsequent `pulse` would distinguish the states. A `clear` after an `arm` cancels the pending flip, while consecutive pulses cannot flip twice without another `arm`.
