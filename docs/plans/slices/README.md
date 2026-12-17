# Slices

A slice delivers one capability through the hexagon layers it needs and no others ([ADR 0022](../../adr/0022-hexagon-slices-and-complexity-evidence.md)). Each slice has a card here, named `<nn>-<name>.md`, written before its code. Copy [TEMPLATE.md](TEMPLATE.md).

A card is the scope of the work. A task that names a slice is the ask for the layers its card marks, and only those. A layer the card marks *untouched* stays untouched; if the work turns out to need it, the card changes first, in its own commit, and the reviewer sees why.

## How a Slice Lands

One slice is one stacked `jj` pull request on the bookmark `stack/<release>/<nn>-<name>`. Its commits run from the inside out, one layer per commit, and each passes every gate on its own:

1. Oracle and specification: the ADR, the capability-registry entry, and the oracle tests. These carry their `Trust-Boundary:` lines.
2. Core.
3. Port.
4. App.
5. Adapter.
6. Bin.
7. Deletion of the code the slice supersedes.

A commit that would mix two layers is two commits.

## Index

| Card | Capability | Status |
| --- | --- | --- |
| [00-governance-and-toolchain.md](00-governance-and-toolchain.md) | Phase 0 slice governance, templates, `develop` ruleset, and Rust 1.100.1 toolchain uplift | Verified on stack |
| [01-tooling-and-capabilities.md](01-tooling-and-capabilities.md) | Capability registry, xtask verifiers, Jujutsu config, and Nix modules | Verified on stack |
| [02-machine-and-driver.md](02-machine-and-driver.md) | Pure `Machine` kernel and unified app effect driver | Verified on stack |
| [03-clock-stamp-boottime.md](03-clock-stamp-boottime.md) | Suspend-safe `ClockStamp` and Linux `CLOCK_BOOTTIME` | Verified on stack |
| [04-lease-and-sqlite-store.md](04-lease-and-sqlite-store.md) | Suspend-safe `Lease`, `nomos-store-sqlite` (`FULL`, `BEGIN IMMEDIATE`), and Loom hardening | Verified on stack |
| [05-warp-and-snapshot-perf.md](05-warp-and-snapshot-perf.md) | Indexed $O(\lvert V \rvert\log\lvert V \rvert + \lvert E \rvert)$ Warp graph and deterministic scaling proof | Verified on stack |
| [06-serde-free-ports-and-stub-prune.md](06-serde-free-ports-and-stub-prune.md) | `serde`-free domain ports, `ControlHandler` in port, and stub adapter removal | Verified on stack |
| [07-single-rpc-cloud-v2.md](07-single-rpc-cloud-v2.md) | Pure `RetryPolicy`, non-zero `request_id`, and single-RPC IPv6 GCP Spot REST | Verified on stack |
| [08-offload-core-and-e1.md](08-offload-core-and-e1.md) | Pure `#![no_std]` offload domain, micro-USD budget gate, and Experiment E1 oracle | Verified on stack |
| [10-offload-app-and-ctl.md](10-offload-app-and-ctl.md) | Driven `nomos-app::offload` reconcile loop and `nomos-ctl` operator CLI | Verified on stack |
| Slice 11 | Offline staging manifest, IPv6 GCS `ObjectStore`, and `nomos-offload-worker` | Verified on stack |
| [12-profile-ablation-e2.md](12-profile-ablation-e2.md) | Empirical cloud validation and `c3d-standard-16-lssd` profile ablation | Verified on stack |
| [13-hybrid-vault.md](13-hybrid-vault.md) | `CipherBlobStore` port and `0700`/`0600` BLAKE3-verified `LocalAgeVault` | Verified on stack |
| [15-mesh-core-ula.md](15-mesh-core-ula.md) | Pure `#![no_std]` mesh domain on `fd4e:6f6d:6f73::/48` and leased IPv4 bridge | Verified on stack |
| [16-mesh-netlink-adapter.md](16-mesh-netlink-adapter.md) | `MeshControlPlane` port, deterministic peer-diff adapter, and Experiment E4 4-node lab | Verified on stack |
| Slice 17 | `nomos-ctl` mesh lifecycle commands, `nomos-mesh` module, and legacy WireGuard engine removal | Verified on stack |
| Slice 19 | Architecture, README, and operator guide alignment with Wave 5 crates and NixOS modules | Verified on stack |
| [20-nix-generation-core-and-substrate.md](20-nix-generation-core-and-substrate.md) | Pure Nix store path, `narinfo`, `GenerationMachine`, `GenerationControl` port, and adapters | Verified on stack |
| [21-in-tree-flake-and-vm-oracles.md](21-in-tree-flake-and-vm-oracles.md) | In-tree Rust 1.100.1 flake builder, consolidated NixOS modules, and VM oracles | Verified on stack |
| [22-nar-worker-and-leased-cache-proxy.md](22-nar-worker-and-leased-cache-proxy.md) | In-tree NAR binary cache signing and host-local leased GCS substituter proxy | Verified on stack |
| [23-nixos-26-11-appliance-archetypes.md](23-nixos-26-11-appliance-archetypes.md) | Reusable NixOS 26.11 appliance archetypes (`gce-hub`, `edge-gpu-cell`) and synthetic demos | Verified on stack |
| [24-anti-gaming-and-frozen-proof.md](24-anti-gaming-and-frozen-proof.md) | Anti-gaming `xtask` verification (`check-test-hygiene`, `fuzz`, `mutants diff`, `verify-slice`), Frozen-Proof skill, and Rust/Nix MCP grounding | Verified on stack |
| [25-inference-dataplane-and-research.md](25-inference-dataplane-and-research.md) | Pure `nomos-core::dataplane` storage, `FS_IOC_FIEMAP`, 4096-byte model alignment, and clock validators, `inference-dataplane` NixOS module, and `E0`–`E3` zero-copy hardware grounding records | Verified on stack |
| [26-moe-expert-tiering-and-research.md](26-moe-expert-tiering-and-research.md) | Pure `nomos-core::dataplane::moe` three-tier expert planner, CPU-vs-PCIe roofline crossover, fixed-slab pager, and `E4`–`E6` MoE hardware grounding records | Verified on stack |
| [27-moe-pin-manifest-and-prefetch.md](27-moe-pin-manifest-and-prefetch.md) | Variable-size MoE pin-manifest planner, look-ahead prefetch scheduler, and basis-point cold-expert skip policy (`ADR 0036`) | Verified on stack |
| [28-moe-knapsack-and-skip-policy.md](28-moe-knapsack-and-skip-policy.md) | Mixed-precision MoE residency knapsack, cold-skip policy variants, and I/O-budgeted look-ahead admission (`ADR 0037`) | In progress |
| [29-sovereign-service-and-observability-seam.md](29-sovereign-service-and-observability-seam.md) | Sovereign service and observability seam (`Spindle`, `Acumen`, and `HexCore`, `ADR 0038`) | Verified on stack |
| [30-halda-silicon-governor-and-debloat.md](30-halda-silicon-governor-and-debloat.md) | Halda-DP edge placement, phase-aware `SiliconGovernor` FSM, `nomos-xtask` `jsonschema` removal, and `nomos-ctl` feature split (`ADR 0039`) | In progress |
| [33-post-von-neumann-governor-and-cold-slab.md](33-post-von-neumann-governor-and-cold-slab.md) | Post-Von-Neumann `ColdSlabAdmission`, `MegakernelOccupancyGuard`, and `EdgeSiliconGovernor` (`ADR 0041`) | In progress |
| [34-many-body-interference-and-three-pipe-admission.md](34-many-body-interference-and-three-pipe-admission.md) | Many-body silicon interference guard (`ManyBodyInterferenceGuard`) and three-pipe MoE expert admission (`ThreePipeExpertPlacement`, `ADR 0042`) | In progress |
| [35-authenticated-mesh-serving-and-idle-park.md](35-authenticated-mesh-serving-and-idle-park.md) | Authenticated private-mesh serving endpoint admission (`MeshEndpointAdmission`) and declarative NixOS idle-park service (`ADR 0043`) | In progress |
| [36-moiric-ratchet-and-realm-custody.md](36-moiric-ratchet-and-realm-custody.md) | Moiric promotion ratchet and public Realms custody admission (`MoiricRatchetAndRealmCustody`) and declarative NixOS public reader service (`ADR 0044`) | In progress |
