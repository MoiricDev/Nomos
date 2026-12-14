# Real Mixture-of-Experts Routing, Look-Ahead, and Cold-Tier Policies (E11–E14)

## Scope

This snapshot records the fourth hardware wave behind [ADR 0035](../../adr/0035-moe-expert-tiering-and-crossover.md) on the same single-GPU edge appliance as [2026-12-14-moe-three-tier-dataplane](../2026-12-14-moe-three-tier-dataplane/README.md) (`4 GiB` GDDR6, `7.1 GiB` single-channel DDR4-3200, 8-core Zen 3, Linux `7.4.0-rc6`). Earlier waves drove expert placement with synthetic skewed traces. This wave replaces them with router decisions recorded from the real `LFM2.5-8B-A1B` `Q4_K_M` checkpoint, executed by a private pure-Rust CPU reference forward pass (`f32` activations over GGUF-quantized weights).

The results are measurements of one model, one corpus, and one machine. Projected per-token costs combine measured parts and are labeled as projections.

## Method

- **Engine check.** The reference engine's tokenizer matched an independent implementation (`llama.cpp` CPU backend) token for token on a mixed special-token and Unicode string. Next-token log-probabilities matched in rank. The residual gap of `0.02` to `0.45` nats narrowed once the reference engine simulated the other implementation's 8-bit activation rounding, which points to numeric path rather than structure. Batched teacher-forced and incremental greedy decoding agreed on `768` of `768` positions.
- **Corpus.** `32` chat-templated prompts in four workloads (tool calling, code, chat, arithmetic), split into `20` calibration prompts (profile building) and `12` held-out prompts (evaluation). Each prompt generated `64` greedy tokens, mostly inside the model's reasoning block.
- **Geometry correction.** Expert parcels are not uniform. In `10` of `22` MoE layers the `Q4_K_M` file stores the down projection at `Q6_K`, so experts there are `7,139,328` bytes instead of `6,193,152`. Each expert is three `4096`-byte aligned extents (gate, up, down), not one contiguous parcel.

## Summary of Findings

1. **`E11` — real routing is far flatter than the synthetic prior.** Each MoE layer spreads traffic over `19` to `30` effective experts (exponentiated entropy). The top `8` of `32` carry `39%` to `67%`. Layers adjacent to attention blocks are the most concentrated.
2. **`E11` — per-expert global placement still beats whole-layer placement, by less.** At the expert byte budget of the best whole-layer split from `E6b` (`2,790 MiB`), held-out decode hit rate rose from `63.6%` (whole layers, earliest first) to `80.9%` (globally most frequent experts from the calibration profile). Cold experts per token fell from `32.0` to `16.8`. A profile built on the held-out prompts themselves reached `81.7%`, so a static profile transfers. In-workload profiles hit `83%` to `89%`, cross-workload profiles `71%` to `82%`.
3. **`E12` — router look-ahead predicts upcoming experts.** Applying a later layer's router to the current residual stream recovered `76.7%` of the actual top-4 one layer ahead, `69.5%` two layers ahead, and `66.2%` three layers ahead. Widening the prediction to `8` candidates covered `92.3%`, `86.8%`, and `83.8%`. Baselines: the most frequent experts per layer (`32.5%` to `33.5%`) and the previous token's experts in the same layer (`44.1%` to `45.1%`).
4. **`E13` — the CPU-versus-PCIe crossover survives a real expert kernel.** A real dequantize-and-multiply expert pass on 8 cores took `0.67 ms` at `1` token, `0.90 ms` at `3`, and `1.02 ms` at `4`. Copying the same `6.19 MB` expert at the measured `6.67 GB/s` takes `0.93 ms`. The crossover sits between `3` and `4` tokens per expert, against `3` in `E4`. The CPU margin at `1` token is `1.39×`, not `2.67×`, because this kernel streams weights at `9.3 GB/s` rather than the byte-summing proxy's `18 GB/s`.
5. **`E14` — cold-tier policies and self-drafting.** On the `768` held-out generation positions, compared with the full model:

| Policy | Top-1 Agreement | Generation NLL Delta (nats) | Tokens per Verify (`K=4` / `K=8`) |
| --- | --- | --- | --- |
| Draft that routes only among VRAM-resident experts | `86.2%` | `+0.500` | `3.51` / `4.74` |
| Cold experts re-rounded to a 3-bit proxy | `97.0%` | `+0.017` | `4.68` / `8.00` |
| Cold experts re-rounded to a 2-bit proxy | `95.4%` | `+0.036` | `4.49` / `7.11` |
| Skip cold experts with normalized gate weight `< 0.20` | `97.7%` | `+0.011` | `4.74` / `8.26` |
| Skip cold experts with normalized gate weight `< 0.10` | `99.3%` | `+0.002` | `4.89` / `8.73` |
| Skip every cold expert | `85.4%` | `+0.520` | `3.54` / `4.92` |

The `0.20` threshold removes `38%` of cold-expert executions; `0.10` removes `6%`. Cold misses fall almost evenly across gate ranks (`21%`, `25%`, `26%`, `28%` from first to fourth), so the top-ranked expert is often the cold one. Verifying `5` speculative tokens touches `245` distinct experts (`54` cold), against `138` (`28` cold) for `2`, which leaves projected cold work per accepted token near unchanged (about `11.0` versus `12.0 ms`). The 2-bit and 3-bit rows re-round already-`Q4_K` weights with round-to-nearest; they bound error roughly and are not llama.cpp's `Q2_K` or `Q3_K` quantizers.

## Verdict Ledger

| Claim | Verdict | Evidence |
| --- | --- | --- |
| Synthetic skew predicts real placement gains | **Falsified** | Synthetic trace gave `59.1%` to `90.7%`; real held-out decode gives `63.6%` to `80.9%` |
| Global per-expert placement beats whole-layer placement at equal bytes | **Confirmed** | Cold experts per token `32.0` to `16.8` (`1.9×`) |
| A calibration profile transfers to unseen prompts | **Confirmed** | `80.9%` versus `81.7%` self-profiled ceiling |
| Router look-ahead can schedule prefetch two layers early | **Confirmed** | Top-8 coverage `86.8%` at distance `2`, against `44.7%` for the best baseline |
| `B* = 3` crossover holds with a real kernel | **Confirmed within one batch step** | Crossover between `3` and `4` tokens |
| Speculative verification amortizes cold experts | **Falsified for this model** | Unions grow near-linearly with verified tokens |
| Low-weight cold experts can be skipped cheaply | **Confirmed** | `38%` of cold executions removed at `97.7%` agreement |

## Not Established

- End-to-end GPU decode throughput; the reference engine runs on the CPU and no GPU kernels exist yet.
- Routing during long tool-call outputs; generations ended mostly inside the reasoning block.
- Quality of real `Q2_K` and `Q3_K` checkpoints, and profile transfer beyond these four workloads.
