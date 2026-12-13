# Slice S12: Empirical Cloud Validation and Profile Ablation (E2, E3, E3b, E5)

Executed on 2026-12-13 against Google Cloud Platform (GCP) an evaluation project in `us-central1-a` under the `$1.33/day` (`$40/month`) Spot budget envelope.

## Live Quota Constraints Observed

Attempting to launch `c3d-standard-30-lssd` (30 vCPU), `c3d-highcpu-60` (60 vCPU), and `c2d-highcpu-32` (32 vCPU) surfaced two active project quotas:

- `CPUS_ALL_REGIONS`: 32 vCPUs globally.
- `CPUS_PER_VM_FAMILY` (`C3D`, `us-central1`): 24 vCPUs.

`c3d-standard-16-lssd` (16 vCPU, 64 GiB RAM, 375 GiB Local NVMe) is therefore the largest `C3D` Local NVMe shape that fits the 24-vCPU family quota without a quota increase.

## E2: Cold Offline Workspace Build Ablation

Both Spot VMs pulled the identical 55.4 MiB offline-vendored Nomos tarball (`gs://sample-offload-cache/staging/e2-nomos-vendored.tar.zst`) over native IPv6, installed `rustc 1.100.1`, and executed `CARGO_INCREMENTAL=0 cargo build --workspace --locked --offline` across all 23 workspace crates.

| Profile | Disk and Scratch | Wall Time | Peak RSS | Memory PSI | Spot Rate | Build Cost (Actual Wall) |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| `c2d-highcpu-16` (control) | 60 GiB `pd-balanced` | 35.28 s | 890 MiB | 0.00 | \$0.2871/hr | \$0.00281 |
| `c3d-standard-16-lssd` (candidate) | 60 GiB `hyperdisk-balanced` + 375 GiB Local NVMe | 32.91 s | 884 MiB | 0.00 | \$0.2006/hr | \$0.00183 |

**Verdict:** Promoted `c3d-standard-16-lssd` into `nomos-core::offload::profiles::PROFILES` (`56 uusd/s`). It reduces build cost by 34.9% (clearing the 20% falsification threshold), finishes 6.7% faster, doubles host RAM (64 GiB vs. 32 GiB), and attaches 375 GiB of Local NVMe scratch with zero memory pressure.

## E3 and E3b: IPv6-Only Worker and Cloud Batch Probes

- **Subnet tier parity:** Compute Engine `v1` and `beta` both require `ipv6AccessConfigs[].networkTier` to match the subnetwork's IPv6 tier (`nomos-ipv6-only-subnt` is `PREMIUM`; `STANDARD` external IPv6 requires a `STANDARD`-tier IPv6 subnetwork).
- **Metadata server behavior:** On Debian 12 `IPV6_ONLY` (`offload-e3-ipv6-smoke`), `http://metadata.google.internal` and `http://169.254.169.254` (via GCE's link-local proxy) returned HTTP 200 immediately, whereas `http://[fd20:ce::254]` timed out (`000`). Worker runners must target `metadata.google.internal` and keep `169.254.169.254` in `NO_PROXY`.
- **Native IPv6 GCS and Local NVMe:** `curl -6` GET and POST to `gs://sample-offload-cache` returned HTTP 200; `/dev/disk/by-id/google-local-nvme-ssd-0` (369 GiB) mounted at `/var/lib/nomos-scratch`; the VM self-deleted cleanly at `maxRunDuration = 300s`.
- **Secret Manager IAM:** `curl -6` reached `secretmanager.googleapis.com` over IPv6 and returned HTTP 403 on `sample-offload-nix-signing-key/versions/latest`, indicating `sa-nomos-worker` requires `roles/secretmanager.secretAccessor` on that secret before production Nix signing.
- **E3b (`CloudBatchSpot`):** `offload-e3b-batch-probe` remained `SCHEDULED / PENDING` past 3.5 minutes on `nomos-ipv6-only-subnt`, compared to 25-second raw GCE Spot boot. `GceSpotInstance` with deterministic multi-zone fallback remains the primary backend.

## E5: Leased IPv4 Bridge on `e2-micro`

`offload-e5-bridge-probe` booted with `accessConfigs: []`, attached an ephemeral `STANDARD`-tier IPv4 via `addAccessConfig` (`ONE_TO_ONE_NAT`, `?requestId=`), detached cleanly back to `[]` via `POST deleteAccessConfig`, and self-deleted at `maxRunDuration = 180s`.
