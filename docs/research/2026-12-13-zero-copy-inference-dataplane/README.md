# Zero-Copy Inference Dataplane Research, 2026-12-13

This research directory documents the hypotheses, experimental contracts, and empirical receipts behind one engineering question: on a Linux accelerator node with tight host memory and a discrete Graphics Processing Unit (GPU), which storage, memory-registration, and kernel-submission primitives eliminate copy overhead between Non-Volatile Memory Express (NVMe) storage and Video Random Access Memory (VRAM)? The architectural boundaries are settled in [ADR 0034](../../adr/0034-inference-dataplane-and-storage-boundaries.md); this directory records what must be measured before any runtime adapter or execution engine adopts those primitives.

## What This Directory Is and Is Not

This directory follows the prose-and-results layout of [2026-09-28-generator-verifier](../2026-09-28-generator-verifier/README.md), not an imported frozen bundle under `snapshot/`. Its documents distinguish three epistemic states explicitly:

- **Established in repository.** Pure domain validators in `nomos-core::dataplane` and evaluation-time NixOS storage assertions in `nix/modules/inference-dataplane.nix`.
- **Hypothesis under test.** Each mechanism proposed in [grounding-plan.md](grounding-plan.md) (`E0` through `E3`), paired with a rival explanation, a negative control, and a decision rule.
- **Empirical result.** Measurements recorded under `results/` only after execution on real hardware with saved machine-readable receipts. Until a record appears in `results/`, a proposed experiment demonstrates nothing.

Hardware-specific `unsafe` Foreign Function Interface (FFI) code, real device paths, and machine inventories live outside public `Nomos` in the isolated private-estate workspace `development/g15-experimental` (binary `g15-experimental`), per [ADR 0028](../../adr/0028-estate-zone-and-hybrid-vault.md) and [ADR 0032](../../adr/0032-nixos-26-11-appliance-archetypes.md). Public `Nomos` receives only the reusable `#![no_std]` domain validators, the secret-free NixOS module, and sanitized empirical result records.

## Files

| File | Contents |
| --- | --- |
| [grounding-plan.md](grounding-plan.md) | Four experiments (`E0` through `E3`) in dependency order: question, rival hypothesis, harness, negative control, measurements, and decision rule |
| `results/` | Append-only empirical result records written after hardware execution and receipt verification |

## Verdict Ledger

No hardware experiment has landed a result record in `results/` yet. Every row below starts as planned and flips only when its result record and receipt exist.

| Experiment | Scope | Status | Result Record |
| --- | --- | --- | --- |
| `E0` | Linux `7.4-rc6` platform baseline, System Management Unit (SMU) fabric clock idle versus keepawake Peripheral Component Interconnect Express (PCIe) sweep, and NVMe `O_DIRECT` floor | Planned | Pending `results/e0-platform-74rc6-and-smu-floor.md` |
| `E1` | Dual-registered Direct Memory Access (DMA) arena (`io_uring` fixed buffers plus Compute Unified Device Architecture (CUDA) host registration) across `A1a` through `A4` and both registration orders | Planned | Pending `results/e1-dual-registered-dma-arena.md` |
| `E2` | Cold 4096-byte Generalized Graphics Unified Format (GGUF) v3 weight streaming (`S1` through `S4`), page-cache and swap isolation, `/dev/ng0n1` passthrough, and 100 percent VRAM checksum parity | Planned | Pending `results/e2-phi4-mini-zero-bounce-streaming.md` |
| `E3` | Decode-step kernel-launch roofline (`288` launches, `G1` through `G5`), mid-layer device-to-host synchronization cost, and `cutile-rs` toolchain check | Planned | Pending `results/e3-phi4-mini-decode-launch-and-sync-roofline.md` |
| `E4` (deferred) | Linux `7.4-rc7` Last-Level Cache (LLC) scheduler delta against `7.4-rc6` | Unchecked and queued | Not scheduled in this wave |
