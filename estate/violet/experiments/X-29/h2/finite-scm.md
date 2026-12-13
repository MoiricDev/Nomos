# Independently generated finite structural models

The independent custodian drew 20 fresh binary structural causal models, two per topology shape. Each case states the graph, full conditional probability tables and independent uniform disturbances shared across factual and counterfactual worlds. The reference uses exact integer enumeration of the Cartesian partition induced by those probability thresholds. The frozen candidate uses the same parser and inputs for both arms. The custodian balanced execution order with 135 cases per starting arm, sealed the answer manifest before model output, and scored all 270 submitted rows.

The 80 base rows cover observation, intervention, a counterfactual for the observed unit, and a counterfactual for a fresh population. Each base row has a bijective rename and a same-answer sham. The custodian also searched for a sign reversal by changing one table entry by exactly 20 percentage points. Thirty bases admitted a reversal and 50 did not. The search kept every predetermined parent and used no replacement. Each pair earns credit only when both answers agree with the oracle, and variants from the same parent share their sampling unit.

| Arm | All rows | Rename pairs | Sham pairs | Available sign-flip pairs |
| --- | ---: | ---: | ---: | ---: |
| Causal operator | 270/270 | 80/80 | 80/80 | 30/30 |
| Association-only operator | 252/270 | 75/80 | 75/80 | 22/30 |
| Fixed `no` prior | 181/270 | 58/80 | 58/80 | 0/30 |

On the 20 base cases per estimand, the causal arm scored 20/20 on all four tasks. The association arm scored 20/20 on observation, 19/20 on intervention, 19/20 on the observed-unit counterfactual and 17/20 on the fresh-population counterfactual. The fixed `no` prior scored 13/20, 14/20, 14/20 and 17/20 respectively.

An aligned observed-unit versus fresh-population pair remains unavailable. The frozen base questions use different reference quantities and ask opposite directional predicates. Their separate grades therefore establish accuracy on each question as written. Testing whether the two targets change the answer requires the same reference quantity and directional question for both.

Both operators produced binary answers on every row. The causal arm also passed six semantic checks. Its finite-panel worker used 108.0 MB peak and 3.367 seconds end to end, including compilation and the checks. The signed worker record is canonical `1731`. The row and paired grade summaries and their hashes are bound in the signed scientific record, canonical `1748`. [Machine-readable finite results](finite-results.json)

These scores cover the supplied full-table language and 20 sampled parents. They support the frozen implementation on this stated finite-model class. Generalization to the original generator's prose and the full set of registered extension conditions remains unresolved. [Official CLadder comparison](native.md) · [Original generator coverage](upstream.md)
