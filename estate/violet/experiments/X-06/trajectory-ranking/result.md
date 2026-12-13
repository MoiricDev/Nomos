# Consistent hidden state improves trajectory ranking

On 3,996 public histories, the exact ranker filtered which hidden
starts and rules were consistent with the whole observed prefix. The
independent-edges rule treated each visible transition as a separate
event. At identical inputs and proposal lists, the exact ranker
verified 4,024 of 7,776 realized paths and the independent rule verified
1,645. Each run selects at most one proposal. If the supplied pool
contains no feasible path to the goal, abstaining earns zero.

| Scored panel | Compatible-start trials | Exact history | Independent edges |
|---|---:|---:|---:|
| Regular rule | 3,888 | 2,105 | 797 |
| Changed rule | 3,888 | 1,919 | 848 |
| Regular rule, matched impossible claims | 2,036 | 1,760 | 507 |
| Changed rule, matched impossible claims | 1,942 | 1,511 | 495 |

The independent evaluator agreed with all **127,017** proposal scores.
Of the proposals, **103,354** followed locally legal visible steps but
could never occur when a single hidden start and rule had to account
for the whole path. In 2,397 histories the frozen pool included a
possible and impossible goal claim with identical actions. The
independent-edges rule selected a globally impossible claim for 2,359
histories overall. In 1,286 histories the pool offered no reachable
goal claim. The full panel is a finite census under its declared law.
The counts do not imply the same frequency in downstream problems.

In the reservoir example, the same three `raise` actions can visibly
go **2 → 3 → 3 → 3** when the hidden direction is up. The sequence
**2 → 3 → 2 → 3** uses individually legal edges and reaches the same
level. It requires switching the hidden direction without a `reverse`
action, so the exact score is zero. The independent implementations
agreed that the first path succeeds under two of four equally likely
compatible initial hypotheses and the second under zero.

## What the experiment establishes

Each history leaves at most six possible initial hypotheses under the
two published rules. Counting the ones that match each complete path
gives its conditional success probability. Selecting the largest count
maximizes the top-one success rate when all initial hypotheses have the
registered equal weights. Strict improvement in both complete rule
panels would also improve the equally weighted mixture and contradict
this bound. The changed-rule panel tests hidden selection between two
known transition rules. It supplies no evidence about extrapolating to
a novel rule. There was no learned energy fit here. A larger latent
state or a new transition law could give a learned ranker a useful
approximation problem. [Protocol](protocol.md)

The optimized Rust 1.100.0 ranker reported a 0.799 µs p95 for internal
enumeration and scoring per history on one physical i7-10750H core.
That clock excludes JSON handling and independent grading. Candidate
generation and the isolated binary together took 6.605 seconds.
The independent grade took 1.203 seconds at the worker command
boundary. The archive records the raw samples and both exact replays.

[Machine-readable result](result.json) · [Ranking implementation](src/main.rs) · [Independent audit](audit.py)

The private archive `/data/violet/x06-finite-trajectory-ranking/evidence.tar.gz`
contains 20 content-verified members and is 1,466,290 bytes. Its SHA-256 is
`68e965a09c3168795ffd065c596e68c14cf9ffa6643b7bb8314109d49ca0b567`.
FabricO11y journal positions 2069–2072 were query-visible with complete
coverage. Fresh sandbox replay reproduced all 3,996 history IDs and 127,017
integer scores exactly.
