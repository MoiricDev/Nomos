# Study X-46 Sealed Results (`0.00 CU` Pre-Flight, Pure `Burn+CubeCL` Qualification & 6-Rung Local Baselines)

## 1. Plain-English Executive Summary

Study `X-46` completed every preregistered **`0.00 CU`** engineering, formal-verification, corpus-hygiene, hardware-qualification, and multi-split baseline gate ahead of paid Colab training Study `X-47` (`<= 3.50 CU`). **Zero Colab Compute Units were spent** (`Current balance: 1461.47 CU`, `Usage rate: 0.00/hr`, `Active assignments: 0`), every local GPU evaluation across `fedora-blade` (`RTX 3060 6 GB`, `3,584 MiB` kernel `dmem` cap) and MadMax `g15-01` (`RTX 3050 Ti 4 GB`, `Linux 7.3.1`, `NVIDIA 620.70.06`) remained inside the **`<= 3,072 MiB`** edge VRAM ceiling with **`0 B` retained VRAM**, and Study **`X-47` is now unlocked (`state: "ready"`)**.

### Headline Takeaways
1. **Caught & Eliminated a `~59.6 MiB/turn` Multi-Turn CUDA VRAM Leak Before Any Paid Spend (`0.00 CU`):**
   - During the initial `X-46` GPU ladder runs, `05-barb-gen2-ready` (`barb-infer --metron-stdio`, pure `Burn 0.22.1 + CubeCL 0.11.4`) grew linearly from **`818.0 MiB`** (`N = 12`, `sansio_holdout`) to **`2,864.0 MiB`** (`N = 48`, `sansio_bench48`) and OOMed at **`3,584 MiB`** during 64-turn `legacy_confirm` (`ManagedMemoryId 284775`).
   - **Root cause:** `resolve_runtime_device` returned `.autodiff()`, `BarbEngine` initialized modules with `require_grad`, `soft_prefix` emitted tracked tensors into `Qwen2Decoder::forward_embeds`, and `FixedKvRingCache::reset()` reset cursors without detaching `layer.k`/`layer.v` — chaining every turn's autograd tape indefinitely.
   - **Fix & Proof:** Switching `barb-infer` runtime execution to pure `Device::cuda(0)` / `Device::flex()`, mapping inference modules via `InnerNoGradMapper + .no_grad()`, and stripping graphs with `.detach().inner()` on `FixedKvRingCache::{new,reset}` eliminated the leak completely. Live `80`-turn CUDA `--metron-stdio` held flat at **`144 MiB`** across turns `1 -> 16 -> 48 -> 80`, `--smoke-vram` measured flat pool bytes (`24,159,232 -> 24,159,232 B`), and `05-barb-gen2-ready` subsequently completed **`12`, `48`, `64`, and `256`-turn** ladders with **`142.0 MiB` peak VRAM, `0 B` retained, and `0` errors**.
2. **All 5 Proof & Telemetry Layers (`L0–L3.5`), Formal Proofs, Parity Oracle & Multi-Host Edge Gates Passed:**
   - **Formal (`jepa-core`):** **Verus** `115 verified, 0 errors` (`2.62s`), **Kani `0.68.0`** `7/7` harnesses / `320` checks (`37.23s`), **Miri** `5+2` tests (`3.1s`).
   - **Candle -> Burn Differential Parity:** `cosine_similarity = 0.9999999999999897`, `max_abs_diff = 1.788e-7`, `top1_agree = true`, `top5_overlap = 1.0`.
   - **Blade CUDA `13.5` + `compute-sanitizer`:** `memcheck`/`racecheck`/`initcheck`/`synccheck` all `0` errors / `0` hazards, `0 B` KV growth (`k=1` vs `k=32`), `admission_m_peak_mib = 2,236.5 <= 3,072 MiB`.
   - **MadMax `g15-01` Edge Gate & `Metron`/`FabricO11y` Integration:** Rootless `youki:/data/oci-bundles/ubuntu2404` `znver3` CUDA build (`elf_max_glibc = 2.39 <= 2.42`) ran cleanly on `g15-01` (`277.4 MiB` RSS, `0 B` retained VRAM, Spindle reverse bridge online at frontier `1` alongside Blade `475`); Metron `barb_integration` passed (`2/2`, zero ML deps in `metron/agent`).
3. **Clean `Split::Train` Corpus (`24,977` Records) & Fresh `SansIO-Bench-48` Coding Benchmark (`48/48` Gold, `0` Overlap):**
   - `train_lease_v1.json` partitions **`24,977` records across `5,941` connected components (`S1..S5`)** with **`disjointness_audit.all_zero = true`** and **`overlap_audit.all_zero = true`** against every `Dev`/`Confirm`/`Holdout`/`Bench-48` split.
   - `SansIO-Bench-48` (`48/48` compiled, pure `#![forbid(unsafe_code)]`, passed offline) has `0` overlap against `X-45`.
   - `H46a + unsat` wire passes `426/426` world sanity checks (`<= 60` Qwen2.5 BPE completion tokens) with Bool sort rejection active in `lower.rs`.
4. **Full `26/26`-Rung Local Evaluation Ladder Establishes `X-47` Reference Baselines & Proves Unified-Envelope Shift Impact:**
   - On `Confirm256` (`N = 256`, `2,500 ms` deadline), sealed `X-45` references achieved **`230/256` (`89.8%`, `wa=7`, `ctrl=1`, `p95=2,345.5 ms`, `2,959.9 MiB`)** for `x45-compact-sir-sft1/hybrid` and **`203/256` (`79.3%`, `ctrl=0`, `p95=2,173.9 ms`)** for `x45-direct-dnf-sft1/hybrid`.
   - On `SansIO-Bench-48` (`N = 48`, `5,000 ms`), `x45-compact-sir-sft1` solved **`24/48` (`50.0%`, `32/48` compiled, `48/48` pure, `p95=4,541.4 ms`)** vs. zero-shot `Q4_K_M` `16/48` (`33.3%`, `+16.67 pp`, `11W/3L`, `p=0.0287`), and **`6/12` (`50.0%`, `7/12` uncensored)** on `SansIO-Holdout`.
   - On `Legacy-Confirm` (`N = 64`) under `X-46`'s unified `[TRUSTED spec_root]` packet-normalized prompt envelope, single-format `X-45` SFT arms scored **`52/64` (`81.2%`)** (`Direct-DNF`) and **`33/64` (`51.6%`, `ooc=18`)** (`Compact-SIR`) — confirming the need for `X-47` to train `B.A.R.B. V0.2` natively on unified `H46a` + packet-normalized `Split::Train`.

---

## 2. Scored 6/7-Rung Evaluation Ladder (`fedora-blade`, `0.00 CU`, Commit `304cbf36`)

Every rung across all four splits passed `<= 3,072 MiB` peak VRAM (`all_vram_ok = true`), exited with **`0 B` final VRAM**, recorded **`0` backend/transport errors**, and emitted `spindle_receipt` custody logs via `workflow/report-run`. Note that `04-barb-gen1-infer` and `05-barb-gen2-ready` run the **untrained** random-initialized `B.A.R.B. V0.2` `Burn+CubeCL` tiny smoke scaffold ahead of Colab Study `X-47` (`ctrl = 0`, `wa = 0`).

### 2.1 `Confirm256` (`N = 256`, `2,500 ms` Deadline)

| Rung | Arm / Prompt Repr | Pass (`<=2.5s`) | Uncensored | `wa` | `ctrl` | `syn` | `ooc` | `to` | `p95` (ms) | Peak VRAM | vs. `01-qwen-alone` |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `01-qwen-alone` | `qwen2.5-coder-1.5b` (`q4`, lexical `direct_dnf`) | `0/256` (`0.0%`) | `0` | `0` | `0` | `256` | `0` | `0` | `1,422.2` | `2,153.9 MiB` | baseline |
| `02-qwen-tools` | `qwen2.5-coder-1.5b` (`q4`, hybrid `direct_dnf`) | `0/256` (`0.0%`) | `0` | `0` | `0` | `256` | `0` | `0` | `1,494.1` | `2,185.9 MiB` | `+0.00 pp` (`p=1.0`) |
| `03-qwen-symbolic` | `qwen2.5-coder-1.5b` (`q4`, hybrid `h46a`) | `1/256` (`0.4%`) | `1` | `0` | `0` | `250` | `0` | `0` | `1,466.4` | `2,185.9 MiB` | `+0.39 pp` (`p=0.50`) |
| `04-barb-gen1-infer` | `Burn+CubeCL` V0.2 untrained (`--eval-prompts`) | `0/256` (`0.0%`) | `0` | `0` | `0` | `256` | `0` | `0` | `11.9` | `0.0 MiB`*(sampled)* | `+0.00 pp` |
| `05-barb-gen2-ready` | `Burn+CubeCL` V0.2 untrained (`--metron-stdio`) | `0/256` (`0.0%`) | `0` | `0` | `0` | `256` | `0` | `1` | `77.1` | **`142.0 MiB`** | `+0.00 pp` |
| **`06-x45-parent-ref`** | `x45-compact-sir-sft1/hybrid` (`Q8_0` UQFF) | **`230/256` (`89.8%`)** | **`235`** | **`7`** | `1` | **`0`** | `9` | `5` | `2,345.5` | `2,959.9 MiB` | **`+89.84 pp` (`p=5.80e-70`)** |
| **`06b-x45-direct-dnf-ref`** | `x45-direct-dnf-sft1/hybrid` (`Q8_0` UQFF) | **`203/256` (`79.3%`)** | `207` | `30` | **`0`** | `11` | `0` | `6` | `2,173.9` | `2,927.9 MiB` | **`+79.30 pp` (`p=7.78e-62`)** |

### 2.2 `Legacy-Confirm` (`N = 64`, Unified `[TRUSTED spec_root]` Envelope, `2,500 ms` Deadline)

| Rung | Pass (`<=2.5s`) | `wa` | `ctrl` | `syn` | `ooc` | `p95` (ms) | Peak VRAM | vs. `01-qwen-alone` |
|---|---:|---:|---:|---:|---:|---:|---:|---|
| `01` / `02` / `03` (`Q4_K_M`) | `0/64` (`0.0%`) | `0` | `0` | `64` | `0` | `991.5–1,306.9` | `2,119.9–2,121.9 MiB` | — |
| `04-barb-gen1-infer` | `0/64` (`0.0%`) | `0` | `0` | `64` | `0` | `10.9` | `0.0 MiB`*(sampled)* | — |
| `05-barb-gen2-ready` | `0/64` (`0.0%`) | `0` | `0` | `64` | `0` | `98.6` | **`142.0 MiB`** | — |
| `06-x45-parent-ref` | `33/64` (`51.6%`) | `13` | `0` | `18` | `18` | `1,373.0` | `2,479.9 MiB` | `+51.56 pp` (`p=1.16e-10`) |
| `06b-x45-direct-dnf-ref` | **`52/64` (`81.2%`)** | `10` | `0` | `0` | `0` | `1,104.1` | `2,319.9 MiB` | `+81.25 pp` (`p=2.22e-16`) |

### 2.3 `SansIO-Bench-48` (`N = 48`) & `SansIO-Holdout` (`N = 12`), `5,000 ms` Deadline, `#![forbid(unsafe_code)]`

| Rung | `Bench-48` Pass (`<=5s` / unc) | `Bench-48` Comp / Pure | `Bench-48` `p95` (ms) | `Holdout` Pass (`<=5s` / unc) | `Holdout` Comp / Pure | `Holdout` `p95` (ms) | `05` / `06` Peak VRAM |
|---|---:|---:|---:|---:|---:|---:|---:|
| `01-qwen-alone` | `16/48` (`33.3%` / `16`) | `22/48` / `48/48` | `3,052.5` | `3/12` (`25.0%` / `3`) | `3/12` / `12/12` | `3,051.2` | `2,121.9–2,153.9 MiB` |
| `02-qwen-tools` | `15/48` (`31.2%` / `15`) | `21/48` / `48/48` | `3,133.0` | `3/12` (`25.0%` / `3`) | `4/12` / `12/12` | `3,076.8` | `2,121.9–2,153.9 MiB` |
| `03-qwen-symbolic` | `16/48` (`33.3%` / `16`) | `22/48` / `48/48` | `3,104.7` | `3/12` (`25.0%` / `3`) | `3/12` / `12/12` | `3,033.0` | `2,121.9–2,153.9 MiB` |
| `04-barb-gen1-infer` | `0/48` (`0.0%`) | `0/48` / `48/48` | `10.5` | `0/12` (`0.0%`) | `0/12` / `12/12` | `570.0` | `0.0 MiB`*(sampled)* |
| `05-barb-gen2-ready` | `0/48` (`0.0%`) | `0/48` / `48/48` | `91.7` | `0/12` (`0.0%`) | `0/12` / `12/12` | `4,978.2` | **`142.0 MiB`** |
| **`06-x45-parent-ref`** | **`24/48` (`50.0%` / `25`)** | **`32/48` / `48/48`** | **`4,541.4`** | **`6/12` (`50.0%` / `7`)** | **`8/12` / `12/12`** | `5,490.1` | `2,575.9–2,863.9 MiB` |

*(Paired contrast on `Bench-48`: `06-x45-parent-ref` vs. `01-qwen-alone` = `+16.67 pp`, `11W/3L/34T`, exact sign-test `p = 0.0287`.)*

---

## 3. Qualification, Formal Proofs, Corpus & Provenance Summary

- **`barb` (`study/x46-gate0-v02`, `ee41e585`):**
  - `xtask verify-formal` (`/data/violet/x46-runs/verify_formal.json`): Verus `115 verified, 0 errors`; Kani `7/7` harnesses (`320` checks); Miri `5+2` passed.
  - `xtask verify-parity` (`/data/violet/x46-runs/verify_parity.json`): `cosine_similarity = 0.9999999999999897`, `max_abs_diff = 1.788e-7`, `top1_agree = true`.
  - `xtask profile-vram` (`/data/violet/x46-runs/profile_vram_cpu.json`): `admission_m_peak_mib = 2,236.5 <= 3,072 MiB`, `kv_ring_4k_fp16_bytes = 117,440,512` (`112 MiB`).
  - `xtask qualify-cuda` (`/data/violet/x46-runs/qualify_cuda_blade.json`): `RTX 3060 sm_86`, `kernel_tests_passed = true`, `pool_20_step_flat_passed = true`, `compute-sanitizer` 4/4 `0` errors / `0` hazards, `profile_k1_kv_growth_bytes = 0`, `profile_k32_kv_growth_bytes = 0`, `smoke_m_peak_mib = 2,236.5`.
  - `xtask qualify-g15` (`/data/violet/x46-runs/qualify_g15_edge.json`): MadMax `g15-01` (`RTX 3050 Ti`, `Linux 7.3.1`, `NVIDIA 620.70.06`), `youki:/data/oci-bundles/ubuntu2404` `znver3` CUDA build (`elf_max_glibc = 2.39 <= 2.42`), `vm_rss_mib = 277.43`, `dmem_current_bytes = 0`, `passed = true`.
  - `barb-train --cpu-smoke` (`50` steps/phase, `/data/violet/x46-runs/barb_cpu_50step_telemetry.json`): Phase 1 `0.2923 -> 0.0333` (`rank_me = 2.9996`, `x17_probe_acc = 1.0`, `l0_fd_max_err = 3.45e-11`), Phase 2 `2.6789 -> 0.7436` (`contrast_margin = 2,515.20`), Phase 3 `0.2699 -> 0.000504` (`titans_frobenius_norm = 0.000711`), Phase 4 `1.0362 -> 0.2105` (`prefix_shape = [2, 32, 64]`).
  - Live 80-turn CUDA `--metron-stdio` flatness check (`/data/cargo-target/barb-burn-cuda/release/barb-infer`, `sha256: 1e3d75cf347d042e6f628c40f0d6365fe99c9fe6ebd25805ab229ea109117c77`): flat **`144 MiB`** across turns `1 -> 16 -> 48 -> 80`, `--smoke-vram` `relaxation_pool_before = relaxation_pool_after = 24,159,232 B`.
- **Cross-Repo Commits & Custody:**
  - `barb`: `study/x46-gate0-v02` (`ee41e585e56a90f7f652bd7ce584418537c5c3f8`)
  - `metron/agent`: `study/barb-v02-ports` (`677cf8a23a3867d1bd60ad889be6467847475f60`, `barb_integration` `2/2`, `767` licenses verified)
  - `FabricO11y`: `stack/compute-verification-telemetry` (`24fd204d043fdb20c0afa4c1cfa4afa1d14cdd89`)
  - `infra`: `feat/g15-madmax-accelerator` (`94ea6b9bb9bf87923a4f0790945ba047222dc17a`)
  - `violet` GPU execution revision: `study/x46-barb-v02-ledger` (`304cbf360e0d1a4b1e1ee13d351ca93886d1a936`), `eval_ladder_receipt` manifests:
    - `sansio_holdout`: `e0f55dd9698baf8ba3768f1711983b987e884dc0918efd797a4b7823cde3ba61`
    - `sansio_bench48`: `4942d0d82c70ae0fff756aa504dc846a1ccf5bf44ded23656a47895454d76fac`
    - `legacy_confirm`: `bb6e0654d6583928d6585508b3968b153736d226352c330baff47807f4ae2217`
    - `confirm256`: `1c8657c8ca98e5f5e494246ad5f1c969e7b1c43eb9f526aa8c4ce7e0eef19c4f`
  - **Corpus & Overlap Audits:** `train_lease_v1.json` (`24,977` records, `5,941` components, `S1..S5`, `overlap_audit.all_zero = true`), `bench48_verify.json` (`48/48` pass, `0` overlap), `export_manifest.json` (`sanity_receipt_sha256: 1f078088...`, `426/426` `H46a` `<= 60` BPE tokens), `study_gpu.json` nomination `sha256: 45f4cb89...`.
  - **Colab Balance:** `1461.47 CU`, `Usage rate: 0.00/hr`, `Active assignments: 0`.
  - **Gate Verdict:** All `X-46` `0.00 CU` gates **PASSED**; Study **`X-47`** (`<= 3.50 CU` Option C JEPA-Native progressive training) unlocked to **`state: "ready"`**.
