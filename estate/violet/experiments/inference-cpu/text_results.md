# Native GPT-2 and Mamba CPU likelihood batching

Four public XSum articles contributed 12 likelihood measurements and 10,752
UTF-8 bytes per pass. Both models preserved the full case, byte, and token
denominators. The replay checked all rows in both counterbalanced pairs and
matched each singleton pass against the archived same-model output. Width four
ran three model calls (one per tier) compared with 12 singleton calls. All
passes used the pinned FP32 checkpoints and six intra-op threads with one
inter-op thread on the same Intel Core i7-10750H.

| Model | Width-four forward throughput ratios | Sandbox speedup including load | Largest paired NLL difference |
| --- | ---: | ---: | ---: |
| GPT-2 | 0.960×, 0.959× | 0.981×, 0.981× | 0.0002494 nats |
| Mamba-130M | 1.265×, 1.242× | 1.193×, 1.177× | 0.0001164 nats |

GPT-2 shortened the two smaller tiers in both pairs. Its 2,048-byte tier took
2.04–2.09 s with batching and 1.86–1.91 s with singletons, reversing the gain
across the full panel. Mamba shortened all three tiers in both pairs. Its
forward process CPU fell from 67.9–69.5 s to 52.5–52.8 s. The measured ratio of
CPU time to forward wall time was about six logical CPUs for GPT-2 in both
configurations and 5.70–5.76 for batched Mamba, down from 5.97 for singletons.

Whole-worker peak memory varied from 552–925 MB for singleton GPT-2 and from
840–844 MB for batched GPT-2. Mamba's peak rose from 537 MB to 983–984 MB in
these receipts. Width four is a supported opt-in for ready Mamba likelihood
articles on this panel with that memory cost. The full GPT-2 panel favored
singleton calls. These two pairs per model describe this workstation, task and
implementation.

[Per-pass evidence](text_result.json) · [Replay procedure](text_run.md)

The local archive is `/data/violet/public-models/inference-cpu-01/text`.
The compact numeric report SHA-256 is
`02dff339ebb584c81fc18805f7bf58c8dff13d06ec7949cf4bcd4edd80151685`.
