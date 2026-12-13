# Unprivileged `olo-g15` Opportunistic Replication & Isolation Specification

`olo-g15` (`<redacted-legacy-tailscale-ip>`, Fedora Server 45, AMD Ryzen Zen3 8C/16T, 7.1 GiB host RAM, RTX 3050 Ti 4 GiB VRAM) is an **opportunistic unprivileged replication target** secondary to `fedora-blade`.

## 1. Transport and Frozen Infrastructure Boundary

- Connect exclusively over Tailscale using the pinned SSH fallback:
  ```sh
  ssh -F /home/kmosoti/Projects/olo-g15/access/ssh_config olo-g15-fedora
  ```
- Account is unprivileged `olo`. Never SSH as `root`, never change SSH keys, `sshd`, Tailscale membership, or firewall rules, and never fall back to a public IP.
- Hardware probes MUST be non-blocking with strict `< 2,000 ms` timeout so offline/sleeping G15 states never stall local Blade campaigns.

## 2. Resource Slice & Unprivileged Containment

- Allocate a dedicated user-scope systemd slice (`violet-g15.slice`) enforcing:
  - `MemoryMax=5368709120` (5.0 GiB hard cap out of 7.1 GiB host RAM)
  - `MemorySwapMax=0` (zero swap)
  - `Nice=10`, `CPUWeight=10`, `IOWeight=10`, `IOSchedulingClass=idle`
  - `KillMode=control-group`, `TimeoutStopSec=5s`
- Existing Fabric/node services running on `olo-g15` remain completely separate from Violet scratch directories and job slices.
- GPU jobs on `olo-g15` require an independent current-boot X-00 VRAM gate (respecting the 4 GiB RTX 3050 Ti ceiling) and MUST NOT assume Blade's `fedora-r620-v3` gate transfers.

## 3. Data Custody & Promotion Rules

- Stage only public SHA-256-pinned fixtures (e.g., `experiments/X-34/` public inputs) to G15. Hidden grading keys, private holdouts, and unsealed training weights remain local on `fedora-blade`.
- Record host ID, kernel, effective cgroup limits, physical-core placement, and `source_revision` in every G15 worker receipt.
- G15 runs serve as independent replication / latency cross-checks; primary Study X-34/X-35/X-36 decisions are powered and adjudicated on `fedora-blade`.
