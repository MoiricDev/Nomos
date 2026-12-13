# What Violet learned from 32 Rust repairs

Violet gave each method the same small broken expression and four examples of the intended behavior. Each editable spot had two legal choices. A proposal source suggested repairs, a selector chose which one to return, and a separate Rust program tried every repair on all 81 possible input pairs. The test can establish correctness for a repair on this domain. The comparison across 32 previously used development cases is exploratory.

| Proposal source and selector | Correct first choice | A correct choice somewhere in the pool |
| --- | ---: | ---: |
| Grammar, ranked using public examples | 22/32 | 30/32 |
| Grammar, ranked using Violet’s learned selector | 28/32 | 30/32 |
| Licensed Rust edit retrieval, public ranking | 17/32 | 18/32 |
| Open-dCoder 0.5B, public ranking | 14/32 | 17/32 |
| Four grammar + four retrieval, public ranking | 21/32 | 29/32 |
| Four grammar + four Open-dCoder, public ranking | 22/32 | 30/32 |
| Four grammar + four retrieval, learned ranking | 28/32 | 29/32 |
| Four grammar + four Open-dCoder, learned ranking | 28/32 | 30/32 |
| Codex Luna Low, one direct answer | 5/32 | 5/32 |

The grammar enumerates allowable changes to the expression. Retrieval uses patterns from 1,320 distinct edits in a license-filtered Rust commit corpus. Open-dCoder uses a public pretrained checkpoint. Violet trained the selector that ranks a fixed pool. Luna Low received the same public task in a fresh session and returned one mask. Development calls produced 32 legal outputs, five correct in block one and zero in block two. Qualification separately produced four legal answers and zero correct. Neither measure establishes general coding ability.

The learned selector closed six of the eight errors made by the public selector in aggregate, with no expansion of the grammar pool. Selecting perfectly from that pool would score 30/32. Reaching 31 would require generating a correct suggestion for at least one of the other two cases. This distinction between *having* a solution and *recognizing* it is the reason to measure proposal and selection separately.

## Does the training data explain the remaining errors?

Two fits used the same optimizer, the same seed and 512 labeled training cases each. The second training sample increased the number of distinct public feature types from 250 to 269 and kept the same distribution of editable-spot counts. A small positive control showed the fitter could learn to choose the correct side of a public tie. Both fits then ranked identical archived suggestions. The original fit scored 28/32 and the diversity-sampled fit scored 26/32. It lost one repair in each block and rescued none. This sampling rule did not help on this test. In both losses the correct and incorrect repairs matched every public example. Replaying the fitted scores showed that the new weights strictly reversed their order both times. The tie-break rule never decided either outcome. Data quality in general, different features and other training procedures remain open questions.

## What earned a place in confirmation?

Neither mixed method finished two cases ahead of the strongest grammar control. The 88 fresh confirmation cases stayed sealed. The largest result here is the change to ranking. Even a retrieval source that covered fewer cases overall found a repair for one case missed by grammar-eight. Its eight-proposal pool also lost 13 cases that grammar covered. Astra predicted that the four retained grammar proposals already covered every case the two mixtures covered. That prediction was wrong. In one first-block case, only Open-dCoder supplied a correct suggestion within the mixture. The public selector picked it first. The learned selector missed it. Grammar-eight independently covered the same case. Retrieval contributed no cases covered exclusively by its suggestions in either four-plus-four mixture. A model can therefore earn a place in a constrained pool for an identifiable reason even when the complete eight-proposal alternative ties it.

Native transfer fixtures qualified for 155 of 164 HumanEvalFix functions and seven Multi-SWE-bench issues across four Rust repositories. The frozen Violet interface requires a typed expression, binary edits and four examples. Five qualified functions met the argument and return types, but none supplied the four examples on Violet’s domain. The repository tasks require Git diffs. These are measured interface limits. No transfer model comparisons were run. [Native grading and compatibility](../../transfer/README.md)

Terra independently reproduced the 608 per-case results for all 19 arms across both blocks. Local proposal execution and Luna’s end-to-end remote time have different measurement boundaries. Both blocks reuse historical public development cases. Some second-block local predictions had already been computed when Astra reviewed block one. Their grades remained unseen. Astra requested the same frozen configuration for block two. The four second-block ablations and all 16 second-block Luna answers ran after that decision. [Machine-readable evidence](result.json) · [Preregistered thresholds](../../protocol.json)
