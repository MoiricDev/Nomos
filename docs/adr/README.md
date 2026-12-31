# Architecture Decision Records

| ADR | Title | Status |
| --- | --- | --- |
| [0000](0000-foundations.md) | Foundations, hexagonal layout, and pinned toolchain | Accepted |
| [0001](0001-headscale-mesh-adapter.md) | Headscale as the preliminary Mesh adapter | Superseded by [0019](0019-wireguard-mesh-and-quic-protocol.md) and [0024](0024-serde-free-ports-and-stub-removal.md) |
| [0002](0002-vault-cipher-adapter.md) | HashiCorp Vault as the preliminary Cipher adapter | Amended by [0018](0018-age-vtpm-cipher-adapter.md) and [0024](0024-serde-free-ports-and-stub-removal.md) |
| [0003](0003-xtask-tooling-crate.md) | Development tooling lives in the `nomos-xtask` crate | Accepted |
| [0004](0004-rust-typed-canon.md) | Canon is authored in Rust and shipped as an inert Canonical IR | Accepted |
| [0005](0005-assessment-vocabulary.md) | Condition, Observation, Assessment, Indeterminate, Obligation, and Settled | Accepted |
| [0006](0006-kernel-contract.md) | The kernel is a pure transition function and owns reconciliation semantics | Accepted |
| [0007](0007-verification-gates.md) | Verification scope and development gates | Accepted |
| [0008](0008-ownership-and-identity.md) | Resource ownership, controller composition, and identity | Proposed |
| [0009](0009-warp-activation-semantics.md) | Warp prerequisite, activation, and reservation semantics | Accepted |
| [0010](0010-effect-recovery-and-fencing.md) | Effect recovery, authority fencing, and disruption budgets | Accepted for the Cell; `fence-interleavings` owed |
| [0011](0011-canon-artifact-encoding.md) | Canon artifact encoding, identity, and versioning | Accepted |
| [0012](0012-event-history.md) | Event history, durability, and retention | Proposed |
| [0013](0013-trust-boundaries.md) | Substrate and Cipher trust boundaries | Proposed |
| [0014](0014-deferred-planning-algorithms.md) | Incremental planning and Plan witnesses wait for measurement | Accepted |
| [0015](0015-generator-verifier-development-model.md) | Generator-verifier development model | Accepted |
| [0016](0016-core-purity.md) | Core purity | Accepted |
| [0017](0017-local-store.md) | The Cell's local store: content and a durable Event Log | Accepted |
| [0018](0018-age-vtpm-cipher-adapter.md) | Age and vTPM Cipher adapter | Accepted |
| [0019](0019-wireguard-mesh-and-quic-protocol.md) | WireGuard Mesh and QUIC Control Protocol adapters | Accepted |
| [0020](0020-reusable-nixos-modules.md) | Reusable parameterized NixOS modules | Accepted |
| [0021](0021-cloud-substrate-port-and-gcp-adapter.md) | Cloud substrate port, GCP adapter, predictive governor, and headless Loom | Accepted |
| [0022](0022-hexagon-slices-and-complexity-evidence.md) | Hexagon slices, a capability registry, and complexity evidence | Accepted |
| [0023](0023-leases-and-sqlite-ledger.md) | Suspend-safe leases and the `nomos-store-sqlite` crash-safe ledger adapter | Accepted |
| [0024](0024-serde-free-ports-and-stub-removal.md) | Serde-free ports, typed cloud drift, and stub adapter removal | Accepted |
| [0025](0025-single-rpc-cloud-port.md) | Single-RPC cloud substrate port and pure retry/id kernels | Accepted |
| [0026](0026-offload-domain-and-budget-gate.md) | Pure `#![no_std]` cloud-offload domain, micro-USD budget gate, and hardware-disk invariants | Accepted |
| [0027](0027-nomos-ctl-and-offload-driver.md) | `nomos-ctl` operator composition root and driven offload reconciliation | Accepted |
| [0028](0028-estate-zone-and-hybrid-vault.md) | External fleet isolation and content-addressed hybrid `age` vault | Accepted |
| [0029](0029-kernel-wireguard-ipv6-mesh.md) | Kernel-WireGuard IPv6 mesh control plane on configurable ULA `/48` | Accepted |
| [0030](0030-nix-generation-and-bootspec-rollback.md) | Nix generation convergence and bootspec deadman rollback | Accepted |
| [0031](0031-in-tree-nar-signing-and-leased-cache-proxy.md) | In-tree NAR binary cache signing and host-local leased GCS substituter proxy | Accepted |
| [0032](0032-nixos-26-11-appliance-archetypes.md) | Reusable NixOS 26.11 appliance archetypes and external fleet separation | Accepted |
| [0033](0033-anti-gaming-verification-and-frozen-proof.md) | Anti-gaming verification flow and the two-room frozen-proof protocol | Accepted |
| [0034](0034-inference-dataplane-and-storage-boundaries.md) | Inference dataplane, storage boundaries, and pure alignment validators | Accepted |
| [0035](0035-moe-expert-tiering-and-crossover.md) | Three-tier Mixture-of-Experts placement and split-compute crossover | Accepted |
| [0036](0036-moe-pin-manifest-lookahead-and-cold-skip.md) | Variable-size MoE pin manifests, look-ahead prefetching, and cold-expert skipping | Accepted |
| [0037](0037-moe-mixed-precision-knapsack-and-io-budget.md) | Mixed-precision MoE residency knapsack, cold-skip policy variants, and I/O-budgeted look-ahead admission | Accepted |
| [0038](0038-sovereign-service-and-observability-seam.md) | Sovereign service and observability seam (`Spindle`, `Acumen`, and `HexCore`) | Accepted; amended by [0045](0045-wg-nomos-tailscale-retirement-and-milieu-seam.md) |
| [0039](0039-halda-placement-silicon-governor-and-debloat.md) | Halda-DP edge placement, phase-aware silicon governor, and tooling debloat | Accepted; amended by [0045](0045-wg-nomos-tailscale-retirement-and-milieu-seam.md) |
| [0040](0040-no-std-ports-and-composable-capability-cli.md) | Pure `#![no_std]` domain ports and composable capability surfaces | Accepted |
| [0041](0041-post-von-neumann-silicon-governor-and-cold-slab-admission.md) | Post-Von-Neumann silicon governor, persistent megakernel guard, and cold-slab admission | Accepted |
| [0042](0042-many-body-silicon-interference-and-three-pipe-admission.md) | Many-body silicon interference guard and three-pipe expert admission | Accepted |
| [0043](0043-authenticated-private-mesh-serving-and-idle-park.md) | Authenticated private-mesh serving admission and idle-park service | Accepted; amended by [0045](0045-wg-nomos-tailscale-retirement-and-milieu-seam.md) |
| [0044](0044-moiric-ratchet-and-realm-custody.md) | Moiric promotion ratchet and public Realms custody | Accepted |
| [0045](0045-wg-nomos-tailscale-retirement-and-milieu-seam.md) | WireGuard overlay cutover and Milieu sovereign seam | Accepted |

A new ADR takes the next number and uses the same layout: Status, Date, Context, Decision, Consequences.

## Statuses

- **Proposed.** The direction the documents follow as a working definition. It does not bind the implementation. Its Acceptance Criteria section names the experiments whose result records would accept it, and until they exist it stays Proposed.
- **Accepted.** Binding. A decision is accepted when the project owner made it, or when the evidence it needs exists. The ADR says which.
- **Superseded** or **Rejected.** Kept, with a pointer to what replaced it. Accepted ADRs are amended only by a dated note or a successor.

## From Research Candidates

The 2026-09-28 research snapshot proposed eight decision bundles. Each is now a numbered ADR.

| Candidate | ADR | Status |
| --- | --- | --- |
| `verification-gates` | [0007](0007-verification-gates.md), [0015](0015-generator-verifier-development-model.md) | Accepted: the gates exist with their negative controls; 0007 amended 2026-09-28 by 0015 |
| `evidence-model` | [0005](0005-assessment-vocabulary.md), [0008](0008-ownership-and-identity.md) | Assessment accepted; ownership and identity proposed |
| `warp-gates` | [0009](0009-warp-activation-semantics.md) | Accepted 2026-09-28 on the evidence of `04-warp-kernel` and `05-transition-kernel` |
| `recovery-authority` | [0010](0010-effect-recovery-and-fencing.md) | Accepted for the Cell 2026-09-28 on the evidence of `05-transition-kernel`; Loom transport waits for `fence-interleavings` |
| `canon-artifact` | [0004](0004-rust-typed-canon.md), [0011](0011-canon-artifact-encoding.md) | Both accepted; the encoding is deterministic Concise Binary Object Representation (CBOR), 2026-09-29 |
| `event-history` | [0012](0012-event-history.md) | Proposed until Phase 2 |
| `boundary-security` | [0013](0013-trust-boundaries.md) | Proposed until the Linux adapter and Phase 6 |
| `future-algorithms` | [0014](0014-deferred-planning-algorithms.md) | Accepted: deferred until measured |
