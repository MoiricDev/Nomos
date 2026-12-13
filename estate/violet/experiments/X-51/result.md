# Results of the first conversational holarchy pilot

On Confirm the learned BARB policy passed 12/16 conversations and the explicit tracker passed 12/16. The paired difference was 0 percentage points with a family-clustered 95% interval of [0, 0]. The learned policy did not clear the registered promotion threshold.

The same carrier update reached Rohobaum after BARB finished a transit check. Rohobaum flagged the Friday commitment and treated the Tuesday commitment as on track. Separate process runs and journal replay agreed for the Friday, Tuesday, correction and cancellation scenarios.

## Complete conversations and intervention pairs

| Split and local policy | Correct episodes | Both episodes in pair correct | Exact replay | Missed risks observed | False alerts observed | Source inspections |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Dev · baseline | 11/12 | 5/6 | 12/12 | 0 | 2 | 2 |
| Dev · learned | 11/12 | 5/6 | 12/12 | 0 | 2 | 2 |
| Dev · reset | 11/12 | 5/6 | 12/12 | 0 | 2 | 3 |
| Dev · wrong | 8/12 | 3/6 | 9/12 | 0 | 2 | 0 |
| Confirm · baseline | 12/16 | 6/8 | 16/16 | 1 | 2 | 0 |
| Confirm · learned | 12/16 | 6/8 | 16/16 | 1 | 2 | 2 |
| Confirm · reset | 10/16 | 5/8 | 16/16 | 1 | 2 | 2 |
| Confirm · wrong | 0/16 | 0/8 | 14/16 | 7 | 0 | 0 |

The learned policy and tracker failed the same four Confirm conversations. The shared interpreter requested clarification when the expected action was to create or cancel a commitment. Both policies missed one expected risk and raised two false alerts. The learned policy issued two additional source inspections.

A different-family donor with the required channel was unavailable for two Confirm episodes and three Dev episodes. Each counted as an incomplete failure in the wrong-history arm. Alert and inspection counts cover recorded events. The reset condition supplies the current input to the frozen predictor. The wrong-history condition substitutes another family’s local observations under the registered matching rule.

## What the pilot establishes

Metron exported 168 counterfactual transitions from twelve Train scenarios. A single 128-epoch fit on Colab used scalar CPU arithmetic on a T4 VM. The operator reserved 0.18 CU. Its immediate account readback showed a 0.00 CU balance change, zero active assignments and zero hourly usage after teardown. A final per-run charge was unavailable.

With the simulator supplying perfect successor states, BARB’s fixed cost function selected the same action as the explicit tracker for all 40 enumerated local feature patterns. The trained predictor selected the same action on 36/40 patterns. The enumeration includes patterns the world may never reach. It characterizes the readout independently of the conversation score. The experiment covers a fixed embedding of six local features, four actions, and eight Confirm families.

[Frozen evaluation protocol](protocol.md) · [Aggregate results and artifact digests](evidence.json)
