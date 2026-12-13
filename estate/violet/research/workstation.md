# Running Violet on the shared Fedora workstation

The workstation serves daily work and other coding harnesses. Run one Violet job at a time. A job includes its compiler, children, data loaders, model and evaluator. Current ceilings and their effective date are versioned in the [resource policy](../workflow/policy.json).

| Resource | Operating envelope |
| --- | --- |
| Host RAM | 16,000,000,000 bytes aggregate and zero swap. Qualification reserves 64 MiB for an external observer and leaves 15,932,891,136 bytes for the main worker with 4 KiB pages. CPU and gated GPU jobs without an observer receive the full 16,000,000,000 bytes with 4 KiB pages. |
| GPU VRAM | 4,000,000,000 bytes total attributable to Violet, including context, libraries, workspaces and allocator caches. The 3,584 MiB operating limiter leaves 241,903,616 bytes below that ceiling. GPU trials require a current-boot X-00 gate for this profile. |
| CPU | No CPU-time quota or fixed thread count. Low CPU and I/O weights, nice 10 and idle I/O scheduling give foreground work precedence under contention. |
| Concurrency | One named, manually launched service in user scope by default. A second launch while it is active is refused. |

## Run, stop and resume

From the repository root, use the CPU launcher for indexed rebuilds, compilations, fixture generation and retrieval. It checks the worker's actual RAM and swap limits, walks the CPU quota hierarchy, and starts the supplied executable after those checks pass. CUDA visibility is empty. Use a CPU-only executable and keep all local computation in the service.

```sh
./workflow/run-cpu -- python3 -B knowledge/build.py --check
```

To keep the readback, pass `--receipt experiments/X-02/runs/<fresh-id>/worker.json` before `--`. The receipt records the exact command, Git revision, policy and launcher hashes, cgroup values, command exit and cgroup memory peak observed at command return. The study receipt pins the actual code and data and records any uncommitted inputs. A service termination before peak capture leaves that measurement unknown. [Launcher and handoff](../workflow/README.md)

Plan work in short, repeatable blocks. If interaction slows, another harness needs capacity or the GPU is busy, press Ctrl+C in the launching terminal or stop the Violet service with `systemctl --user stop violet-research.service`. Retain the last complete block, mark the attempt interrupted and resume with a new receipt. Use aggregate pressure, available RAM and device headroom to interpret timing. Reading mail, browser activity or other jobs' inputs is unnecessary. An idle sample only describes the sampling instant. [Kernel cgroup controls](https://docs.kernel.org/admin-guide/cgroup-v2.html) · [systemd 259 resource control](https://www.freedesktop.org/software/systemd/man/259/systemd.resource-control.html)

## Hardware observations

The 17 November 2026 inventory recorded Fedora 44, an i7-10750H with six cores and twelve hardware threads, 31.2 GiB visible RAM and an RTX 3060 Laptop GPU with 6,144 MiB physical VRAM. The NVIDIA driver reported 615.78.08 and CUDA driver interface 13.4. The shell lacked `nvcc` on its PATH. The earlier 50% CPU quota and 1 GiB memory readback in that observation describe the historical probe. [Inventory and original control readback](../knowledge/workstation.json)

The 18 November policy-v1 run repeated the readback. It recorded the same CPU-only RAM and CPU ceilings. [Worker receipt](../experiments/X-00/runs/20261118-policy-v1/worker.json)

The unprivileged worker lacked `dmem.max` and `misc.max`. Its namespace query returned exit zero with the text `Unable to get memory limit: Not Supported`. GPU qualification requires a concrete bound and allocation evidence from the worker and memory APIs the chosen backend will use. An alternative per-client limiter needs separate accounting for every client and its attributable overhead. The X-00 protocol starts with a low-limit rehearsal in a quiet window. [Worker limit response](../experiments/X-00/runs/20261118-policy-v1/limit.json) · [X-00 protocol](../experiments/X-00/README.md) · [NVIDIA memory partitioning](https://docs.nvidia.com/deploy/mps/615/mpsv3-memory-partitioning.html)

## Host activation

Fedora kernel 7.3.4 and NVIDIA R620 passed the active 3,584 MiB limit with CUDA 13.5. The root-owned helper is installed with an exact-command sudo grant for Violet. Ordinary launches refresh qualification when the boot or compatible platform identity changes. They use the 2 GiB physical desktop reserve, zero swap and the same single-worker policy. [Live matrix](../experiments/X-00/runs/fedora-r620-v3-ready-20261118/gate.json) · [GPU launch procedure](../workflow/README.md#gpu-qualification-and-parity)
