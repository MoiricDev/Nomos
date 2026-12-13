# Check rule disagreements against executable action histories

The [warehouse census](census-result.md) found differences between
rules even when both agreed with the released histories. Recombining
example transitions supplies only a partial account of reachability.
Test the missing step in a separate small environment whose reference
implementation determines which actions are possible and whether the
goal was achieved.

Use Gymnasium 1.2.3 Taxi-v3 with rain, passenger destination changes
and rendering disabled. Reuse the locally staged release. Pin the
Taxi module to SHA-256
`158cfeb253c008139b86e83eaaf90a40ab30552bf29e8f02cd795aefe28838cf`.
The source defines a successful delivery through native termination.
Attempted actions, passenger state, reward, and successful completion
carry distinct meanings. Explore all six submitted commands, including
penalized and blocked commands the simulator accepts.
[Published simulator source](https://github.com/Farama-Foundation/Gymnasium/blob/365080941ea3a815ac09e57a7d4ee263a142651d/gymnasium/envs/toy_text/taxi.py)

Project the published deterministic transition table and all 300 states
with positive reset probability from the pinned simulator. Run a native
Rust breadth-first search from each reset state. Stop expanding a
branch after native termination and restrict histories to 30 commands.
At each transition, compare six fixed success rules with native
termination. Select the shortest disagreement in each case, breaking
ties by numeric action sequence. An exact rule and a differently
written rule are controls. Four weakened rules cover action, state,
argument and prerequisite confusions.

| Rule | Declares completion when |
| --- | --- |
| Exact | A drop-off was requested with the passenger onboard at the requested destination. |
| Equivalent control | The passenger is at the requested destination after the action. |
| Arrival | The taxi is at the requested destination after the action. |
| Attempt | A drop-off was requested. |
| Unload | The passenger changed from onboard to offboard. |
| Missing passenger | A drop-off was requested at the requested destination. |

Keep results from the native search sealed before independent scoring.
The scorer starts from independently located native reset seeds,
reconstructs reachable behavior from ordinary `reset` and `step`, checks
shortest disagreement or bounded agreement, and replays each witness
on the native simulator. The development check passes if every emitted
witness replays, both controls agree on the declared domain, and at
least one weakened rule has a validated shortest witness. Report each
rule separately and record any unexpected disagreement before using it
in a reviewer trial.

This measures a search procedure around prewritten rule variants and
an executable simulator. The reference goal comes from the author
implementation. The screen supplies neither a natural-language
translator error rate nor a comparison against a model with identical
simulator access. The next such comparison needs matched evidence,
charged simulator calls, and clean as well as deliberately wrong rules.
