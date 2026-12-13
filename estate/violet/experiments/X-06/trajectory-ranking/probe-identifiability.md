# When short probes hide a changed rule

In a public capacity-three reservoir development fixture, each law starts
at a visible level from 0 to 3 with either hidden direction equally likely
and no pending reversal. A movement request adds or subtracts one in the
hidden direction and clips to the available range. A boundary-flip variant
additionally reverses direction after clipping. A delayed-reversal variant
queues each manual reversal until after the next movement, canceling pairs
of queued reversals. The combined variant applies both changes.

The audit enumerated every visible start, both directions and every word of
one to four actions over raise, take and reverse. It compared each reset
probe's exact multiset of visible traces under the laws. The immediate-law
traces matched the released X-02 reference on all 960 tested executions.

| Rule change | Distinguishing probes, 2 actions | Distinguishing probes, 3 actions |
| --- | ---: | ---: |
| Add a boundary flip | 8/36 | 48/108 |
| Delay manual reversal without a boundary flip | 0/36 | 32/108 |
| Delay manual reversal with a boundary flip | 0/36 | 32/108 |

No one-action probe distinguished any pair of laws. Even observing every
one- and two-action reset probe would leave the presence of manual reversal
delay unresolved under the equal-direction prior. For example, start at
level 1 and apply reverse, raise, raise. Immediate reversal gives either
the visible path 1 → 0 → 0 or 1 → 2 → 3. Delayed reversal gives either
1 → 0 → 1 or 1 → 2 → 1. One movement after reverse can expose either
direction under both laws. A second movement reveals whether the reversal
already occurred.

## Future paths after the same observations

The follow-up enumerated new three-action trajectories from a visible
prefix. It fixed the goal before scoring, kept options unchanged across
laws, and searched for a reversal in the order of two candidate paths.
Among the 856 prefixes compatible with the combined rule, 808 were also
compatible with a training rule. There were 374 prefix and future-action
queries with a strict reversal over at least one other compatible law.

For example, the prefix **0 → 1 → 2 → 2** after raise, raise, reverse
fits both immediate reversal and the combined rule. Given the goal 2 and
the future actions raise, reverse, raise, immediate reversal supports
**2 → 1 → 1 → 2** and the combined rule supports **2 → 3 → 3 → 2**.
Independent replay reproduced both histories, the hash-drawn goal, and
the opposing probability-one versus probability-zero results. It also
reproduced the two- and three-action probe counts and the shared-prefix
counts. [Public development specification](probe-development-spec.md)

For the combined rule, a ranker given the public four-law library and an
equal prior selected 5,769 verified paths over 23,328 realized trials from
the prefix alone. Exact two-action reset signatures raised that to 5,875
(+0.45 percentage points). A privileged ranker given the active law chose
5,911. This panel retains goals that the available future action word
cannot reach. These aggregate counts come from the development
enumerator. The independent check covered the diagnostic witness and
alias counts. The scores measure information available under four known
public possibilities. No fitted ranker or unknown deployment law was
tested. [Probe counts](probe-identifiability.json) · [Future-path counts](probe-future-options.json) · [Known-law ranking result](result.md)

Independent witness readback SHA-256
`eb6c1a54e8d921d11e371b74e2eb39ae6cf74fc581f32d0d0c04f7707c9e83d8`.
