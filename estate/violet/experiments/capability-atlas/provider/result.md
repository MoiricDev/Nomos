# Luna Low on the fresh XSum panel

## Reference-overlap scores

The independent grader verified the hosted output and receipt hashes, joined all arms to the release summaries by exact source ID, then used Porter-stemmed ROUGE. Scores are macro F1 on the 0–100 scale.

| Arm | ROUGE-1 | ROUGE-2 | ROUGE-L |
| --- | ---: | ---: | ---: |
| Luna Low | 37.95 | 14.43 | 28.93 |
| NCM native | 45.74 | 21.97 | 38.44 |
| First source sentence | 18.50 | 2.41 | 13.69 |

| Paired ROUGE-L contrast | Mean difference | Wins–ties–losses |
| --- | ---: | ---: |
| NCM native vs. First source sentence | +24.75 | 7–0–1 |
| NCM native vs. Luna Low | +9.51 | 6–0–2 |
| Luna Low vs. First source sentence | +15.24 | 6–0–2 |

| XSum source ID | Luna Low | NCM native | First source sentence |
| --- | ---: | ---: | ---: |
| 38322594 | 14.29 | 37.50 | 15.00 |
| 35194738 | 29.41 | 50.00 | 9.76 |
| 38781058 | 39.13 | 27.91 | 14.04 |
| 40181128 | 30.77 | 46.51 | 4.55 |
| 35345872 | 15.69 | 19.05 | 17.02 |
| 32148941 | 46.15 | 60.47 | 5.26 |
| 37066439 | 36.00 | 26.09 | 32.79 |
| 40787080 | 20.00 | 40.00 | 11.11 |

The earlier 16-article panel remains a separate descriptive result. Its ROUGE-L means were 27.01 for Luna Low, 23.77 for NCM, and 10.90 for lead. The fresh panel measures wording overlap for eight public articles. Source support is assessed in the separately blinded audit. Training exposure to these public articles is unknown. [Historical XSum result](../../intelligence-modules/result-01.json)

## Cohort and execution

The eight public XSum test articles are rows 16–23, disjoint from the previous 16. Each provider input re-encoded exactly to the unpadded GPT-2 IDs in the corresponding NCM trace. Three articles were truncated at 512 tokens. The first-sentence lead was identical on the full article and its visible prefix for every case. The provider received a one-sentence summarization instruction and the visible article text.

Codex CLI 0.167.1 returned eight nonempty responses in eight unique ephemeral sessions using `gpt-6-luna` at `low` effort. The adapter accepted the pinned projection and rejected a modified projection before dispatch. The two groups of up to four concurrent sessions took 7.337 seconds together. Per-case CLI preparation through exit took 2.815–3.677 seconds (median 3.438). The CLI reported 71,576 input tokens, 347 output tokens, zero cached input tokens and zero reasoning output tokens. Billing and backend compute are unobserved.

## Evidence and replay

The local archive is `/data/violet/public-models/capability-atlas-01/provider`. It contains the public projection, adapter source archive, launch contract, ordered predictions and attempt receipts, hosted terminal status and the grader result. The public projection SHA-256 is `2d4a91ed21c63a6eb6558f83e2d140566c1f0d2a7975eaa8580ff09f451a7099`. The provider predictions SHA-256 is `a62089759e15f61c18bf7f4daaf9b15bc211ead1c9e73c470ca1788668eb3473`. The eight attempt receipts hash to `23659740723f70ad0392a4086cf30a4b9ca41fa9d93c6f73d120051b8970e40d`.

The protocol and public projection preparation source are frozen at `1ea15b4b445c9f951b46a3bf6c2de148317e50c6`. The hosted and scoring wrappers are frozen at `f8edc6fdfd0e0c8bb664ce5f09111d7875f4aded`. The first preparation worker failed on a missing Transformers import before dispatch. The successful retry used the installed NCM tokenizer environment under offline settings. Both receipts remain in the archive.

The score report SHA-256 is `ab838d3c1fa50d607b2955676da16b529012c7a93cef337d4facc6b4c3dc0495`. The archive checksum list is `evidence.sha256` with SHA-256 `559f34cf966889495efafb25906baf48d023050218ec064bfdf11fbc451dd65c`.
