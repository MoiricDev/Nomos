# Can Violet detect an impossible trajectory?

An action program can execute legally and miss the goal. A proposed
trajectory also claims an observed value after each action. It can be
impossible even when each claimed step is legal in isolation. Track this
difference using the three released X-02 world simulators at capacities
3, 5 and 7.

For each world and capacity, enumerate every initial visible level, every
three-action prefix and every possible initial hidden state under both
known transition rules. The declared law gives equal prior probability
to each initial hidden value and to each rule. Candidate inputs reveal
the world, capacity, prefix actions and observed values. They do not
reveal the chosen hidden value or rule. Where two initial hypotheses
lead to the same present state, preserve both contributions to the
probability. Each observed history is presented once to the candidate.

Select a goal by a dedicated SHA-256 draw from the public history before
forming any proposals. Use all 27 three-action programs. For each
program enumerate sequences of individually legal visible steps, allowing
successive edges to come from different hidden states. Where possible,
reserve a pair with the same program and goal where one complete
trajectory is possible among the supported hypotheses and the other is
impossible. Those criteria use only the published laws and the same
public history seen by the ranker. Fill the remaining positions by a
fixed hash order to at most 32 unique trajectories and independently
order the final options by hash. Keep histories whose goal has no
successful candidate. The same candidate set is scored under all
realizations consistent with that history.

Compare a history-conditioned integer ranker with a visible-state
approximation. The former counts which of at most six initial
hypotheses make a trajectory succeed. Pick the first maximum in the
frozen order and abstain at zero. The latter ranks goal-ending proposals
by the product of one-step visible probabilities, under a uniform
hidden value and rule at each step. For both, verify the entire chosen
path under each realized hidden start and rule. An independent grader
recomputes every count from the original reference function after the
candidate exits. Use the same fixed goal and candidate list for both
rankers. Aggregate the exact success count and report both rule panels
and the subset with matched impossible goal claims.

For a fixed input, (k(c)/n) is the conditional success probability,
where (n) is the number of compatible initial hypotheses and (k(c))
is how many realize all checkpoints and reach the observed goal. An
argmax maximizes expected top-one success under this law. A randomized
ranker only averages these probabilities. With every initial hypothesis
equally represented within each group and both regime panels included,
strict gains in both panels are impossible against this exact
reference. A one-panel gain is possible by trading off the other.

This is a before-fitting decision on a known finite law. Its evidence
requires exact counts, zero discrepancy on independent replay, a
matched impossible claim and explicit coverage of both rules. Treat
unexplained disagreement as a failed run. The result can establish
where the known simulator makes extra ranking unnecessary. The original
energy-learning question remains empirical for a source of unknown
transitions or for a state space where explicit enumeration is costly.
