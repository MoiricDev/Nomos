# A constant answer changes the interpretation of native counterfactual scores

All four answering systems and two constant-label baselines were judged against the same CLadder source labels. The three columns are different question types. All 87 rows are retained, including invalid responses.

| System | Association (15) | Intervention (39) | Counterfactual (33) |
| --- | ---: | ---: | ---: |
| Causal operator | 13 | 30 | 15 |
| Association-only operator | 13 | 19 | 7 |
| Direct Qwen 1.5B | 8 | 15 | 16 |
| Codex Luna Low, strict parser | 0 | 0 | 1 |
| Always answer Yes | 8 | 18 | 13 |
| Always answer No | 7 | 21 | 20 |

On interventions the causal operator beat its restricted control, the direct model and both constants. On counterfactuals it beat its restricted control, while always answering No scored 20/33 and Qwen scored 16/33. Luna produced 86 format-invalid responses across the 87 rows. Only nine of the ten story-disjoint groups contributed both higher rungs. These scores describe the enrolled panel. They leave broad causal generalization unresolved.

The table extends the [earlier native comparison](causal-native.md) by identifying the stronger constant counterfactual baseline. [Enrollment and independent scoring](../scientific-decision.md)
