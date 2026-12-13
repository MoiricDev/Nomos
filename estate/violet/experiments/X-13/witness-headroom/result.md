# Counterexamples help finite Rust repair, and the two selectors tie

Twenty-four of the 48 X-18 development roots had several repairs
that fit every public example. The replay treated each of the 100
compatible repairs in those roots as a possible target in turn.
Every feedback method could query the same checker at most twice.
A rejected proposal yields the first input on which it differs
from the target and the target's exact output. That observation
can rule out several remaining candidates at once.

| Policy | Correct selections out of 100 | Certified out of 100 | Checker calls |
| --- | ---: | ---: | ---: |
| Training-only prior, zero feedback | 24 | 0 | 0 |
| Prior ordering with exact counterexample | 100 | 75 | 176 |
| Minimax ordering with exact counterexample | 100 | 75 | 176 |
| Minimax ordering with pass or fail only | 68 | 48 | 176 |

A selection returned after the last checker call can be correct
without a full-grid proof. Both witness policies tied on both
endpoints and the checker call totals at every root. Exact witness
feedback had a measurable role. Changing how the next candidate
was selected yielded zero additional correct selections or proofs.
The standalone witness control already saturates the selection
endpoint, so this route stops before a held integration run.

The bounded Rust worker passed its lexical witness and deterministic
tie test. A separate Python implementation matched the prior,
entire 81-input grammar behavior, and all 24 ambiguous-root result
records. The census covers two reused development families with all
compatible targets counted uniformly. It leaves real cross-process
handoff cost, authority and generalization for a separate
integration experiment. No held answers entered the census.

Fabric011y entry 2115 binds the bounded attempt.
[Protocol](README.md) · [Machine-readable summary](result.json)
