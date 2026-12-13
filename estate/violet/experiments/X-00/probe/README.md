# X-00 CUDA allocation probe

This probe qualifies two CUDA Driver API paths on the selected sm_86 device. The
sync path uses `cuMemAlloc` and `cuMemFree`. The pooled path uses
`cuMemAllocAsync` and `cuMemFreeAsync` on the current device pool and reports
its used and reserved bytes. Both launch an ahead-of-time cubin and an
NVRTC-compiled kernel from Rust and read back the results. Each in-budget
allocation is filled across its full range and checked at both ends.

Rust 1.100.0, cudarc 0.19.10 and the CUDA 13.4 API bindings are pinned. The
driver and NVRTC are dynamically loaded. Use the private CUDA 13.5 SDK staged
for the Fedora workstation. CUDA 13.4.3 is the fallback. All six trials must
use the same toolkit label and SHA-256 of the NVRTC library. Switching toolkit
or NVRTC library requires a fresh matrix. From the probe directory, set `VIOLET_CUDA_HOME`
to its root, then build entirely in the CPU worker.

```sh
../../../workflow/run-cpu -- cargo build --locked --offline --target-dir target
../../../workflow/run-cpu -- "$VIOLET_CUDA_HOME/bin/nvcc" -arch=sm_86 --cubin kernel.cu -o sm86.cubin
../../../workflow/run-cpu -- cargo test --locked --offline
../../../workflow/run-cpu -- python3 -B test_qualify.py
```

In the reserved qualification window the launcher starts
`python3 -B observer.py SOCKET UUID BDF` outside the capped worker. It supplies
the observer socket, GPU UUID, eight-digit-domain PCI BDF and hard cap in
`VIOLET_GPU_OBSERVER`, `VIOLET_GPU_UUID`, `VIOLET_GPU_BDF` and
`VIOLET_GPU_HARD_MIB` respectively. The supervisor directly launches
`target/debug/violet-gpu-probe <sync|pool> sm86.cubin` with
`CUDA_VISIBLE_DEVICES` set to the same UUID. This dedicated cgroup must contain
only the supervisor and probe and have no descendants. These trials cover one
CUDA context and stream under aggregate cgroup accounting. Multi-client or
descendant execution needs its own qualification evidence.

Run each cell in a fresh worker cgroup. For each backend the 768 MiB run must
receive `VIOLET_GPU_MATCH_BYTES` from its own 512 MiB JSONL
`allocation_plan` event's `request_bytes` for phase `contrast`.

| Hard cap | Warm workload | Contrast |
| --- | --- | --- |
| 512 MiB | Hold a 16 MiB working buffer and both kernel modules | Request enough to reach 520 MiB of projected charge, expect CUDA code 2 |
| 768 MiB | Repeat the same warm workload | Replay the exact 512 MiB request, expect success |
| 3584 MiB | Hold the warm workload and a touched bulk allocation near 3552 MiB | With both buffers live, request enough to reach 3592 MiB of projected charge, expect CUDA code 2 |

Before CUDA is loaded, the probe reads cgroup v2 membership and the device's
root `dmem.capacity`, and leaf `dmem.max`, `dmem.min` and
`dmem.current`. Linux v7.2 emits explicit region rows, including zero
current/minimum and an unlimited maximum for an unconfigured region.
The probe uses `dmem.peak` when exposed. Otherwise it reports the maximum
sampled `dmem.current` as a lower bound on the true peak, alongside the
separate worker-sampled peak. A missing required controller file or region
row, nonnumeric readback, wrong device, charge
above the expected hard limit, or soft limit other than zero causes refusal.
The probe compares live observer credentials and cgroup ancestry with the
worker's and cross-checks the observer's physical total against the root
device capacity. A scoped memory query can report the quota as the device's
total and is unsuitable for proving physical headroom.

Before each allocation the probe checks the greater of charged bytes and
the observed drop from baseline free memory, along with the requested bytes
and 16 MiB allowance for allocation rounding. The resulting projected usage
must fit within 4,000,000,000 bytes, and at least 2048 MiB of physical free
memory must remain. Every trial requires 5656 MiB physical free at the idle
baseline, covering the 3584 MiB cap, 8 MiB deliberate overshoot, rounding
allowance and desktop reserve. The X-50 inference profile keeps the same requested allocations, worker cap,
and rounding allowance with a 1,192 MiB desktop reserve, requiring 4,800 MiB
free at idle. Select it with `workflow/qualify-gpu X-00 --ensure --x50-inference`.
The matrix receipt identifies the profile. The limits also apply with the
kernel modules and bulk allocation still live. Ambient desktop changes affect the free-memory
measurements, so a reserved window remains necessary. The receipt includes
physical memory observations, kernel GPU accounting, host memory peaks and
OOM counters. The probe synchronizes, trims the pool, releases the context
and checks that cgroup charge returns to zero. The worker performs the final
check after probe exit.

Archive each six-run matrix under `experiments/X-00/runs/`. Put each `worker.json` and `probe.jsonl` under its
`<cap>-<backend>` directory. The worker binds probe output and executable
inputs by SHA-256. The checker requires matching workstation identity, paired
replay, synchronized kernel read-back, attributable allocation-time refusal,
operating evidence and release on both paths.

```sh
../../../workflow/run-cpu -- python3 -B qualify.py "$matrix" "$matrix/gate.json"
../../../workflow/run-cpu -- python3 -B qualify.py "$matrix" "$matrix/gate.json" --check-existing
```

Set `matrix` to the absolute archive directory for these commands.
Its proof uses repository-relative paths so another checkout can verify the
archived bytes. Python tests run synthetic trials in temporary directories
through a separate test path with an explicit synthetic evidence label.
The checker recomputes integrity links and verdicts. These hashes detect
receipt drift and do not authenticate against a party able to replace the
entire evidence tree. The launcher must also compare the proof to its live
GPU, boot and input identity.

[Linux v7.2 dmem controller](https://github.com/torvalds/linux/blob/v7.2/kernel/cgroup/dmem.c#L746-L839)
· [Linux cgroup v2 documentation](https://docs.kernel.org/admin-guide/cgroup-v2.html#dmem)
· [NVIDIA memory partitioning and reported memory](https://docs.nvidia.com/deploy/mps/620/mpsv3-memory-partitioning.html)
