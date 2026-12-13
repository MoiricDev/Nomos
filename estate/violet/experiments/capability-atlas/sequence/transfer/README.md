# Sequence projection replication on WikiText-2

The same GPT-2 and Mamba-130M checkpoints scored 16 distinct Wikipedia
article prefixes from the published WikiText-2 raw test split. Each article
contributed 256 bytes, for the same 4,096 UTF-8 bytes per model. The
[prospective protocol](protocol.md) fixed the following directional
threshold before scoring. The signed byte-weighted difference had to be
positive and at least 12 article deltas had to exceed 0.000001 bits/byte.
The comparison was sham minus zeroed for GPT-2 and zeroed minus sham
for Mamba. [Input manifest](inputs.json)

Salesforce release commit `b08601e04326c79dfdd32d625aee71d232d685c3`
provides test Parquet SHA-256 `5f1bea067869d04849c0f975a2b29c4ff47d867f484f5010ea5e861eab246d91`.
The projected JSONL SHA-256 is `cf037b1f58a02c40f86d936e83417a10f5629ff70a96a195b9277c04dba1afd4`.
Both native workers used candidate commit `5fd1b72202c0568b546758dbae3c2a39ea83adb0`.

| Model | Baseline | Zeroed | Sham | Zeroed − sham | Oriented signs +/0/− | Directional rule |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| GPT-2 | 1.360708 | 1.380524 | 1.392654 | -0.012130 | 13/0/3 | Met |
| Mamba-130M | 1.306182 | 1.339908 | 1.336834 | +0.003074 | 9/0/7 | Missed |

Scores and differences are in bits per UTF-8 byte. The Rust readback
matched the original, sham, zeroed and restored matrix hashes against
the XSum study. Restoration reproduced all native scores exactly. The
bounded workers took 10.41 seconds for GPT-2 and 23.98 seconds for Mamba,
including preparation and all four model states. The report records separate forward wall and
process CPU time for each state.
[Per-article results, controls and costs](result.json)

These 256-byte Wikipedia prefixes test transfer to a different benchmark
source at a single short context length. The main XSum panel covered
256 to 1,536 bytes. Pretraining overlap is unknown. The transfer reports
its own descriptive decision and leaves the registered XSum contrasts
and their atlas-wide significance decisions unchanged.
[Main XSum study](../README.md) · [Replay](replay.md)

Raw source-only fixtures, predictions and worker receipts are under
`/data/violet/public-models/capability-atlas-01/sequence/transfer`.
