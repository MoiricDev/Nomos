# Executable histories distinguish delivery from arrival or attempted action

The pinned Taxi simulator exposed four incorrect completion rules
from **all 300 legal reset states**. The exact rule and the differently
written control agreed with native completion on the checked histories.
The independent scorer reproduced all 1,800 shortest-witness decisions
and replayed all 1,200 witnesses through ordinary simulator steps.
[Protocol](taxi-protocol.md) · [Pinned simulator](https://github.com/Farama-Foundation/Gymnasium/blob/365080941ea3a815ac09e57a7d4ee263a142651d/gymnasium/envs/toy_text/taxi.py)

| Completion rule | Starts with disagreement | Longest shortest witness |
| --- | ---: | ---: |
| Drop off at requested destination with passenger onboard | 0/300 | None through 30 commands |
| Passenger ends at requested destination | 0/300 | None through 30 commands |
| Taxi arrives at requested destination | 300/300 | 8 commands |
| Any drop-off attempt | 300/300 | 1 command |
| Passenger exits the taxi | 300/300 | 10 commands |
| Drop-off at requested destination with passenger check omitted | 300/300 | 9 commands |

From reset seed 416, pick up the passenger and immediately drop them
off. This unloads the passenger at their original landmark. The
simulator continues the episode and applies the ordinary step penalty.
The rule that treats any unloading as delivery declares completion.
Requesting a drop-off immediately from that same reset gives a second
witness: the empty taxi attempts an action and the episode continues.

Use executable replay when a proposed rule would authorize an action
or declare a goal complete. Express action, state, and outcome as
separate fields at the module boundary. The warehouse result explains
why agreement on two histories leaves a rule open. This pilot shows
how a simulator can settle a disagreement about its own reachable
trajectories. The tests use prewritten rule variants in deterministic
Taxi on a 30-command horizon. The results leave general translation,
practical action search in larger worlds, and reviewer advantage at
matched access open. [Warehouse mutation census](census-result.md)

Projection, compilation, two tests, and byte-identical native replay
took 0.83 seconds on one CPU core. Corrected independent grading
took 1.77 seconds and checked 2,400 live transitions across 400
reachable nonterminal states. The first scorer confused a rule's
positive output with disagreement. Its failed run is retained. The
corrected scorer checked disagreement against native termination and
used the original sealed predictions. The three FabricO11y records
are 2269, 2270, and 2271. [Machine-readable evidence](taxi-result.json)

The follow-up compared the model's choices and the native checker's
decisions with the same reachable records. [Paired rule review](taxi-review-result.md)
