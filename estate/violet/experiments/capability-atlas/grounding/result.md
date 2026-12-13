# XSum grounding audit: H1 safeguard

The preregistered native-versus-lead safeguard fails: 0/8 native summaries and 8/8 lead summaries were nonempty and fully supported by their exact visible prefixes. The paired native-versus-lead count is 0 wins, 0 ties and 8 losses. This does not decide the separate ROUGE-L or familywise significance tests. The provider arm is secondary; its separate assessment is below.

| XSum ID | Native | Lead | Decisive native issue in the visible prefix |
| --- | --- | --- | --- |
| 38322594 | No | Yes | Garbled pledge and unspecified act; the source describes conditional harm if data are made unavailable. |
| 35194738 | No | Yes | Age 76 is absent; the cause fragment is ambiguous and no cause is given. |
| 38781058 | No | Yes | Rose's given name, event and alleged Garcia lead are not established; the reported standings put Rose first. |
| 40181128 | No | Yes | The surname is given but the first name and claimed career statement are absent. |
| 35345872 | No | Yes | The claimed temporary Google restriction is garbled and unestablished; a court imposed the prior ban. |
| 32148941 | No | Yes | Position, club, name and current knee injury are unestablished; the knee injury mentioned was in the previous term. |
| 37066439 | No | Yes | First name and third individual gold are absent; the unfinished women's event claim is inconsistent or ambiguous. |
| 40787080 | No | Yes | Over 500,000 displaced in Gujarat is unestablished; the prefix reports 450,000 affected. |

The independently blinded second reader agreed on the binary decision for all 16 summaries: 8/8 native and 8/8 lead, with zero binary disagreements. Assertion boundaries and status labels differ in places, including the golfer and flooding claims; none changes either reader's binary decision. The primary judgment remains the registered decision. This small public cohort and two readers do not establish population accuracy; samples and raters are not independent draws. The lead summaries are extracts, and recognizable wording can reveal arm identity despite shuffled per-case aliases. Empty and failed outputs were absent in this block. Judgments use only the model-visible text; omitted context and external facts cannot establish support.

Protocol was frozen at `e9523f899276b927e430f8b995c64ae296ea5c6e` before candidate viewing. Frozen masked packet SHA-256 `a23e47099b7d48a0ac089ab0317d3b1be861a8fd9a8ddbc73a97c20a3fa4d25d`; primary judgments `6cd8b09e594c119cc2a4b3ab4743cdfc8cd5d6e0fbc250179f69b18287985c9c`; second reader `b491d124c2802dab0c4ac0cc77afd2eb27cfc9d16e1a5bd0b824da24f5dcbce5`; withheld mapping `7208b78047d43f4ba1d5bd8aa0ca5ec311069a9a4f2aaa432987dc91f14005f4`. The frozen raw judgments with atomic claims and minimal evidence spans are retained locally under `/data/violet/public-models/capability-atlas-01/grounding/primary-block1.json` and `/data/violet/public-models/capability-atlas-01/second-reader/block-01-judgments.jsonl`; the packet and mapping are in `ncm/grounding-block-01/`. Input and tokenizer digests are bound in its private mapping and freeze receipt.

## Secondary provider assessment

The primary assessor found 2/8 fully supported provider summaries. The second reader found 1/8; binary agreement was 7/8, with disagreement on `35345872`: whether the statement that removal requests would be reviewed implies review of every request. Overall agreement across all three arms was 23/24. The provider block arrived separately and was recognizable as the provider arm, so it was not arm-masked. Neither result alters the H1 safeguard.

| XSum ID | Primary fully supported | Principal reason if not supported |
| --- | --- | --- |
| 38322594 | Yes | — |
| 35194738 | No | The duplicate first name and nickname conflicts with the given name in the prefix. |
| 38781058 | No | Both golfers' given names are absent. |
| 40181128 | No | Cole's given name is absent. |
| 35345872 | Yes | The second reader considered the scope of review ambiguous. |
| 32148941 | No | The injured player's name, team, position and current injury type are not established. |
| 37066439 | No | Doull's given name is absent. |
| 40787080 | No | The opening reference to “the state” has no explicit antecedent in the visible prefix. |

In the last case, interpreting Gujarat as the contextual antecedent would raise the primary count to 3/8. The second reader accepted Gujarat as the antecedent but judged the estimate and causality wording ambiguous, so its count stays 1/8 under that change alone. These are strict prefix-support decisions, not claims that missing names or locations are false.

The second packet SHA-256 is `558ddfbf68163c3c6e5ac023006db3af05feb82ac18d4bc0a8b90502007db37a`; frozen primary judgments `396b5f1415f032d7076ceda740cbf5f01b3d1a4b8ed6adc17138f8b90b07cd2e`; second reader `ab2f7301d55fe565a25b4a1dcd1e64cf6c6a364923803fd2da32f1b8466ba90d`; private mapping `32bd29967d5bbddeb3bb5707ab22fc0bfdf688fd5c22ab10e5495aa9a20cf5e0`. Detailed judgments are retained alongside block 1 in `grounding/primary-block2.json` and `second-reader/block-02-judgments.jsonl` in the local archive. All eight provider outputs were nonempty.
