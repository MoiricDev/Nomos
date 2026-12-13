# 05 — Pure-IPv6 GCP REST Provider & Live Read-Only `diff` (`crates/gcp-provider`)

- **Jujutsu Change ID:** `zmlzzqpq`
- **Crate:** [`crates/gcp-provider`](../../crates/gcp-provider/Cargo.toml)

## What We Built & Why

`crates/gcp-provider` bridges `ReconcilerCore` (`crates/reconciler`) and `shell::runtime::run_runtime` to live GCP REST v1 endpoints (`serviceusage`, `compute`, `iam`) via `google-cloud-auth 1.19.0` + `reqwest 0.13.5` (native IPv6 + `rustls`), without pulling heavy generated API mega-crates:

- **`src/spec.rs` (257 LOC, pure Sans-I/O):** Maps every `moiric` topology URN to its exact GCP REST inspect/create paths, Pure-IPv6 JSON payloads (`autoCreateSubnetworks: false`, `enableUlaInternalIpv6: true`, `stackType: "IPV6_ONLY"`, `DIRECT_IPV6` solely on `node-ctrl`, internal-only `node-vcs` and `node-agent-harness`), and deterministic UUIDv4 `requestId` derived from BLAKE3 `idempotency_key`.
- **`src/diff.rs` (217 LOC, pure Sans-I/O):** Classifies HTTP responses into `InSync`, `Missing`, `Drifted`, `ApiNotEnabled`, `PermissionDenied`, `LocalManaged`, or `Error`, and renders tabular drift reports.
- **`src/executor.rs` (227 LOC, Tokio shell):** Implements `shell::runtime::ProviderExecutor` in two strict modes:
  - `ProviderMode::DryRunInspect`: strictly read-only GET requests (`$0.00` spend), refusing mutations.
  - `ProviderMode::Apply`: idempotent POST creation with `requestId` UUIDv4, gated in the CLI behind explicit `--confirm-apply`.
- **CLI extensions (`crates/reconciler/src/cli.rs` + `src/main.rs`):** Added `green-infra diff` and `green-infra apply --confirm-apply`.

## Live Verification on `moiric` (`$0.00` Read-Only)

Running `cargo run --offline --target-dir target -- diff --project moiric --impersonate-sa green-infra-deployer@moiric.iam.gserviceaccount.com` against live GCP returned **0 errors, 0 permission denials**:
- `3 IN_SYNC` (`drive`, `iam`, `iamcredentials` APIs enabled)
- `6 MISSING` (`compute`, `batch` APIs disabled; 4 least-privilege node Service Accounts absent)
- `9 API_OFF` (VPC, IPv6 subnet, static IPv6, firewalls, 20 GB disk, 3 VMs awaiting `compute.googleapis.com`)
- `6 LOCAL` (`drive.store/*`, `gcp.batch/node-ci-runner`, 4 `wg.peer/*` converged via Drive/Nix/Batch)

## How to Inspect & Verify

```bash
cargo test -p gcp-provider --offline --target-dir target
cargo run --offline --target-dir target -- apply --project moiric # refuses safely without --confirm-apply
cargo run --offline --target-dir target -- diff --project moiric \
  --impersonate-sa green-infra-deployer@moiric.iam.gserviceaccount.com
```
