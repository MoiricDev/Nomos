# Scoped verification protocol

The frozen input is the exact evaluator JSON Lines file named in the [transition-world release audit](../../X-02/runs/capacity-matched-v1/audit.json). The released worlds define finite synthetic systems. This study checks four statements against that input and the [world specification](../../X-02/families/fixtures/worlds.json).

| Claim ID | Statement and scope | Required evidence |
| --- | --- | --- |
| `reservoir_state_closure` | One reservoir action preserves a valid visible level and hidden direction. The domain covers capacities 3, 5, and 7, both regular and shifted rules, every level from zero through capacity, hidden values 0 and 1, and the three released reservoir actions. | Exhaust all domain tuples. The complete count is 216. |
| `reservoir_unit_motion` | The absolute level change in one action is at most one over the same domain. | Select the first violating step in the stored order of shifted reservoir rows. Replay the named action at the witnessed state and show the level change exceeds one. |
| `long_rotor_replay` | Long-horizon rotor observations agree with the local transition checker. | Sample the first six distinct rotor groups in the `long_horizon` evaluator partition in stored order, including every distinct hidden start in those groups. Collapse repeated alias rows. Replay each transition and compare the full visible projection. Record the available group count. |
| `unreleased_rotor_capacity` | Released rotor observations at capacity 9 agree with the local transition checker. | Count rotor rows at capacity 9 across the frozen evaluator. An absence of observations yields Unknown. |

The versioned result is a JSON object with `schema: 1`, `evaluator_sha256`, and `claims` in table order. Each claim has `id`, `scope`, `verdict`, and `evidence`. The serialized scope and evidence fields are fixed below.

| Claim | Scope | Verdict and evidence |
| --- | --- | --- |
| State closure | `mechanism: reservoir`, `capacities: [3,5,7]`, `shifted: [false,true]`, `actions: ["raise","take","reverse"]`, `horizon: 1` | `Proved` with `checked_transitions` |
| Unit motion | Same as state closure | `Refuted` with `group`, `capacity`, `shifted`, `step` (zero-indexed), `action`, `before`, and `after` |
| Rotor replay | `mechanism: rotor`, `partition: long_horizon`, `sample_groups: 6` | `Tested` with `groups` in selection order, `available_groups`, `checked_traces`, and `checked_steps` |
| Unreleased capacity | `mechanism: rotor`, `capacity: 9` | `Unknown` with `observed_rows: 0` |

The finite proof covers the exact enumerated model and scope. Technical failures stop the run rather than reporting an assurance verdict. Independently check the input digest, all states in the proof scope, the witness's provenance and replay, and the sample and absent coverage. The independent checker must reject an edited report that promotes either partial or absent evidence to Proved, and one that forges the replay witness.
