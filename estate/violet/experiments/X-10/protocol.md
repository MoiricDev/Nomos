# Missing telemetry and causal claims

Use the digest-pinned released transition evaluator. For each long-horizon group, select the lexicographically first replay among the primary object and canonical action spelling, then query its fourth transition. The answer is the command at that transition if it changes the visible value, or no change if the values are equal. This is causal truth within a deterministic, single-command world. It does not measure causal identification in a live host.

Every case emits action and effect records for the eight transitions. An effect describes whether the value changed. A close record announces the required fourth-transition effect revision and the end of the scope. Apply each perturbation to every selected trace. The action ID, effect sequence, revision and close records are available to every method.

| Scenario | Injection |
| --- | --- |
| Clean | Deliver commands and effects in logical order; close after the final effect. |
| Reordered | Hold the fourth command until after its effect, and deliver the fifth command immediately before that effect. |
| Missing command | Drop the fourth command. |
| Missing effect | Drop the fourth effect. |
| Correction | Deliver the correct fourth effect at revision 2, then a delayed revision 1 with the change flag reversed. |
| Lost correction | Drop the correct revision 2 fourth effect. The close record still specifies it. |
| Missing close | Drop the scope close record. |

The arrival control uses the last command preceding the fourth effect in delivery order; it uses the last fourth-effect report it sees. If evidence is missing, it abstains. The indexed control joins commands and effects by sequence and prefers the highest revision it saw. The scoped method requires the close record, the target command, and the exact effect revision advertised at close. It consults the latest valid evidence; a missing prerequisite or conflicting evidence of equal revision yields unknown.

Measure natural coverage and false changes (effect claimed where none occurred), false no-change claims, and wrong-command attributions. Also compare at exactly the scoped method's claim count in each scenario and over all scenarios. Rank control claims by presence of the expected close, same-ordinal command and advertised revision, then stable group identifier and scenario. Pick the first required number. The rank does not see the oracle answer. Show both matches so abstention does not hide the coverage tradeoff. Treat controls with fewer eligible claims than the scoped method as invalid matches.

Before scoring, hash the corpus lock and the exact two implementations. An independent verifier reconstructs the full case and truth set from the published evaluator and checks every terminal decision, selected claim, and reported count. Promotion for this workload requires fewer false claims than both controls at globally matched coverage, no false scoped claims where a source is known absent, and median processing under 200 ms with a 1 MiB incremental heap ceiling on the full fixed corpus. Measure five repeats over prebuilt data, plus a separate `tracemalloc` pass. Keep timing separate from deterministic evidence.
