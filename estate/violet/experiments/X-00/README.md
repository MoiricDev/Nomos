# X-00 · GPU worker qualification

Under the historical 2 GB device and 4 GB host profile, on Fedora kernel 7.3.4 with NVIDIA driver 620.70.06 and CUDA 13.5, all six allocation trials passed on 18 November 2026. The largest kernel device-memory peak was 1,858,055,648 bytes. All six workers freed their device memory at exit. The CUDA pool retained backing after a refused request. The verifier requires unchanged live bytes, matching backed charges within the allocation rounding allowance, zero pool reservation after trimming, and zero final cgroup charge. [Historical gate and receipts](runs/fedora-r620-private-receipts-20261118/gate.json)

Use the verified CUDA 13.5 SDK path and a fresh run ID after a boot or configuration change. [Workstation workflow](../../workflow/README.md#gpu-qualification-and-parity)

```sh
./workflow/qualify-gpu X-00 <fresh-id> --toolkit "$toolkit"
```

The command runs synchronous and pool allocation trials at 512, 768 and 3,584 MiB, then independently verifies the matrix and emits a current-boot gate on success. The reserved external observer uses 64 MiB of the 16 GB host budget. [Operating limits](../../research/workstation.md) · [Follow-on parity command](../../workflow/README.md#gpu-qualification-and-parity)

The 3,584 MiB matrix passed on the active Fedora setup. Headless Candle and Burn runs exercised new qualification and cached reuse through the ordinary worker. [Live matrix](runs/fedora-r620-v3-ready-20261118/gate.json) · [Automation evidence](runs/unattended-v3-20261118.json)

## Evidence required for a pass

1. In a reserved window, identify the GPU, driver, worker, allocation APIs and accounting owner. Read back the actual cap for the worker that will execute the backend. For a per-client limiter, verify the client is attached, count context and server overhead attributable to Violet, and restrict the trial to the qualified client topology. A job with multiple independent allowances needs an aggregate bound.
2. Use a low-limit rehearsal first. Demonstrate that a small in-budget allocation succeeds. Confirm that allocation-time refusal follows a change in the configured bound with ample physical headroom, using the same API and worker setup. An OOM caused by desktop usage, fragmentation, or host RAM pressure is inconclusive.
3. At the operating limiter setting of 3,584 MiB and absolute aggregate ceiling of 4,000,000,000 bytes, include warmed context and library overhead. Count weights, gradients, optimizer state, activations, workspaces and allocator caches. Demonstrate a valid in-budget case and refusal of a request crossing the cap. Bound the attempted overshoot in advance so a faulty limiter still leaves the desktop reserve. Release allocations promptly and check recovery. A request that could exhaust the physical GPU is unsuitable for this workstation.
4. Record limit readback, effective worker identity, allocation type, requested bytes, result, GPU and host peaks, physical headroom, and cleanup. A readback from another namespace, an uncovered allocation path, or a successful over-limit allocation leaves the gate closed. Retest after material worker, driver, or backend allocation changes.
