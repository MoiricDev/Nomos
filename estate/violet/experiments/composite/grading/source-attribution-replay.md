# Mixed-pool source attribution on development

Grammar-four was recovered from the frozen grammar ranking and checked as a subset of grammar-eight and of both mixed pools. For each of the 32 development cases, the independent evaluator scored each submitted mask over all 81 inputs. A valid mask shared by grammar-four and another source counts as grammar. An externally-only covered case has a valid mask outside grammar-four and no valid mask inside grammar-four. The externally-only case counts were cross-checked against the stored development valid-mask sets.

| Block | Mix | Grammar-four covered | Externally-only covered | Public first correct on externally-only cases | Unary first correct on externally-only cases |
| --- | --- | ---: | ---: | ---: | ---: |
| 1 | Open-dCoder | 14/16 | 1 | 1 | 0 |
| 1 | Retrieval | 14/16 | 0 | 0 | 0 |
| 2 | Open-dCoder | 15/16 | 0 | 0 | 0 |
| 2 | Retrieval | 15/16 | 0 | 0 | 0 |

The single Open-dCoder case missed by grammar-four was covered by full grammar-eight. Full Open-dCoder mix and grammar-eight had identical casewise first-fix and coverage outcomes in both blocks. The full retrieval mix lost one covered case and one first fix against grammar-eight in block one and tied in block two. These are development results and do not establish held-out performance. The independently repeated grade-free union check confirmed that grammar-four union the recovered external-source four exactly reproduces all 96 public, fixed and unary mixed-pool memberships in each block. The producer's corresponding union receipt SHA-256 values are `dd09ed12c4cb20b0ed82520cbf098f43857d0a347f51452b2d54beceec4e6144` and `62d1d225105220d8e985c126882daa46e18f8c9bcff20791d6c6ad5579698750`.

The local aggregate reports are `/data/violet/composite-v1/custody/attribution/dev-01-report.json` (SHA-256 `03a26685d53339d4c83f905aac6b3126792f4295a10261f997fb367cdfd54abd`) and `dev-02-report.json` (`04f42d3c6399ab26b58283b902c4c013674a53b4d74b0c44ab383536e4a350e0`). The attribution verifier source SHA-256 is `dc2dee80c2d6203427afd769630a2b39076ebb6b8e93466ff1c38aaae8948c8c`. Their input hashes are embedded in each report; the shared bounded worker receipt SHA-256 is `78f2c75f4ed7a0772869eef1b857fa0d9160a71410180483925340a35e5bd9e9`. Grammar-four originated in frozen quota streams with digests `ce98d7b51420a9de6e91122e959dbc9aa11828b567e9b499da9360908bae1d31` and `b6e94c6f3c058bb4635ea28749fe65e94116c5b6fd17685c765a17a8f194e78f`; the extracted four-mask input digests are in the aggregate reports.
