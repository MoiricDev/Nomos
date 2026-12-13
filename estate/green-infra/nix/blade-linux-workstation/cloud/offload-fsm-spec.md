# Versioned Cloud-Offload State Machine & Observability Spec (`schema_version = 2`)

**Goal:** Replace ad-hoc GCP offload scripts and reactive leak cleanups with a **deterministic, versioned finite-state machine (FSM)** with **pedantic observability**, **fail-closed budget enforcement**, **scoped zero-orphan guarantees**, and **split-brain-proof reconciliation** within the `\$40.00/mo` GCP credit envelope.

---

## 1. Hard Invariants (Fail-Closed & Strictly Scoped)

1. **Scoped Zero-Orphan Reaper (Never Touch Unrelated Resources):**
   - Automated reaper actions in project `moiric` (`us-central1-a`) are **strictly restricted** to compute instances and disks matching **BOTH**:
     - Label: `managed_by=offload-port`
     - Name regex: `^offload-[a-z0-9-]+$`
   - **Hard Deny-List:** Never delete `node-ctrl`, `node-vcs`, `node-observability`, or any unlabeled instance/disk/snapshot. Any unlabeled or non-matching resource emits a read-only `AUDIT_WARN` signal for human review — **never** an automated delete.
   - Outside active `PROVISIONING | RUNNING | DRAINING_CACHE | TEARDOWN` jobs, scoped offload resources MUST satisfy: `offload_instances == 0` and `offload_disks == 0`.
   - Bucket invariant: `gs://moiric-offload-cache` (`US-CENTRAL1`) enforces lifecycle TTLs (`staging/` <= 7d, `sccache/` & `nix/` <= 30d).
2. **Budget Envelope (`\$40.00/mo` = `40_000_000` micro-USD hard ceiling):**
   - All accounting uses integer **`u64` micro-USD** (`1 USD = 1_000_000`).
   - **Dynamic Fixed Overhead:** Read live from `monthly_overhead` in SQLite (currently `\$1.00/mo` for `gs://moiric-offload-cache` after user-authorized deletion of stopped legacy disks on `2026-12-05`; automatically reflects any newly detected fixed disk costs via `AUDIT_WARN`).
   - **Pessimistic Reservation at `ADMITTED`:** Reserve `worst_case_micro_usd` using the GCE 60-second billing floor (`max(60, max_run_secs) * sku_rate_per_sec`) atomically inside a SQLite `BEGIN IMMEDIATE` transaction before any GCP create RPC.
   - **Day-1 Smoothed Trajectory Gate:** Reject admission if EITHER:
     1. `today_reserved_plus_spent + worst_case > 1_330_000` (`\$1.33/day`), OR
     2. `fixed_overhead + ((month_spot_reserved_plus_spent + worst_case) * 30 / max(day_of_month, 3)) >= 40_000_000`, OR
     3. `worst_case >= remaining_headroom`, OR
     4. Any job is currently in `SUSPECT_UNREAPED` (fail-closed until reaped).
3. **Zero Lost Compilation Work & Native GCS Caching:**
   - Spot workers use **`sccache`'s native GCS backend (`SCCACHE_GCS_BUCKET=moiric-offload-cache`, `SCCACHE_GCS_KEY_PREFIX=sccache/`)** — **never `gcsfuse`** (avoids Class A/B metadata storms; intra-region `us-central1-a` <-> `US-CENTRAL1` transfer is `\$0.00/GB`).
   - Nix cache uploads enforce atomic ordering: upload all `.nar.zst` payloads **before** publishing `.narinfo` manifests, signed with ephemeral `0400` tmpfs key fetched via GCE metadata IAM (`sa-offload-worker-1`).
4. **Hardware Deadman Self-Destruct Fuse (Explosion-Proof):**
   - Every Spot VM is created with deterministic name `offload-<job_id>`, idempotent GCP `requestId` UUID, `maxRunDuration = max_run_mins + 5m`, `instanceTerminationAction = DELETE`, and `autoDelete = true` on every attached disk — plus an on-VM `systemd` shutdown timer and ACPI preemption hook that flushes `sccache` locally. Even if the workstation loses power mid-job, GCP atomically reaps the VM and disk.

---

## 2. Explicit Job State Machine (`v2`)

```
INIT
  └─[BEGIN IMMEDIATE: budget_ok & suspect==0 & lease_acquired]─> ADMITTED
ADMITTED
  ├─[gcp_create_ok(requestId, maxRunDuration, autoDelete=true)]─> PROVISIONING
  └─[create_error | rpc_timeout]─────────────────────────────────> TEARDOWN
PROVISIONING
  ├─[ssh_ready & metadata_key_loaded]────────────────────────────> RUNNING
  └─[provision_timeout | error | lease_expired]──────────────────> TEARDOWN
RUNNING
  ├─[job_exit_0 | job_exit_nonzero | wall_timeout]───────────────> DRAINING_CACHE
  └─[preempted_dead | unreachable | lease_expired]───────────────> TEARDOWN
DRAINING_CACHE (hard deadline <= 25s)
  ├─[sccache_flushed & nar_uploaded_before_narinfo]──────────────> TEARDOWN
  └─[drain_timeout | ssh_lost | preempted_dead]──────────────────> TEARDOWN
TEARDOWN (bounded retry: N=3)
  ├─[scoped_delete_ok & poll_offload_instances==0 & disks==0]────> VERIFIED_REAPED
  └─[retries_exhausted]──────────────────────────────────────────> SUSPECT_UNREAPED
SUSPECT_UNREAPED (blocks new INIT -> ADMITTED fail-closed)
  └─[manual_or_reconciler_verified_gone]─────────────────────────> VERIFIED_REAPED
VERIFIED_REAPED
  └─[reconcile_micro_usd(max(60, wall)) & release_reservation]───> ARCHIVED
```

### Concurrency & Split-Brain Fencing
- Every active job holds a monotonic lease record `(job_id, owner_pid, generation, lease_expires_mono_ns)` refreshed by its owning process.
- Periodic reconciler ticks **NEVER** touch a job whose `lease_expires_mono_ns` is valid and whose `owner_pid` is alive. Only expired leases (crashed coordinator) transition to idempotent GCP recovery (`TEARDOWN`).
- Every state transition writes an append-only event row `(job_id, schema_version, generation, from_state, to_state, mono_ts, wall_ts, gcp_op_id, cost_micro_usd, evidence_hash)` into local SQLite.

---

## 3. Pedantic Observability Signals

| Signal | Source | Alert / Gate Condition |
| :--- | :--- | :--- |
| **Scoped Offload Drift** | `gcloud compute instances/disks list --filter="labels.managed_by=offload-port"` vs. active FSM set | Any scoped resource with 0 active jobs -> immediate `DRIFT` alarm & scoped reaper |
| **Unlabeled Cloud Drift** | Full project `instances/disks/snapshots` list minus scoped offload resources | Any unexpected unlabeled resource -> read-only `AUDIT_WARN` (never auto-deleted) |
| **Cache Hit & Waste Ratio** | `sccache --show-stats` + per-job `reconciled_cost_micro_usd` on failed/timed-out runs | Alert if wasted Spot spend exceeds `5%` of monthly spend |
| **Billing Drift** | Sum of ledger `reconciled_cost_micro_usd` vs. GCP Billing | Alert if discrepancy exceeds `10%` |
| **Bucket Footprint** | `gcloud storage du -s gs://moiric-offload-cache` | Alert if bucket exceeds `30 GB` (`~\$0.60/mo`) |

---

## 4. Machine Profile Policy (Cost-First, Performance-Second)

| Profile | SKU (`us-central1-a` Spot) | Rate | Default / Hard Cap | Use Case |
| :--- | :--- |---:|---|---|
| `build-cuda` *(default)* | `c3-highcpu-22` (22 Sapphire Rapids, 44 GiB) | `\$0.36/hr` | `60m / 120m` | Default heavy Rust, CUDA, and Nix closures (best IPC/dollar) |
| `build-fast` | `c2d-highcpu-32` (32 Milan, 64 GiB) | `\$0.54/hr` | `60m / 120m` | Embarrassingly parallel multi-crate Rust workspaces (`> 20` crates) |
| `mem-quant` | `c3-highmem-8` (8 AMX, 64 GiB DDR5) | `\$0.18/hr` | `60m / 180m` | `4B–14B` CPU quantization and high-RAM jobs |

---

## 5. Implementation Path (Inside `green-infra`)
- Implement the FSM & reconciler in **Rust `1.100.1`** (`green-infra` adheres to **No Python**), reusing `green-reconciler`'s generation-fenced deterministic state machine patterns and emitting JSON telemetry into `FabricO11y`.
- Pin the compiled binary at `~/.local/opt/green-infra/bin/offload-port` + `~/.local/bin/offload-port`.
