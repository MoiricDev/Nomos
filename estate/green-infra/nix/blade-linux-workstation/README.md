# `blade-linux-workstation`

Declarative Nix sub-flake inside `green-infra` managing **`fedora-blade`** (Razer Blade 15 Base `RZ09-0369` — permanently docked, AC-powered engineering & agentic workstation running **Fedora 44 → Fedora 45 + stable Linux `7.4.1+`**).

## Layout

| Path | Responsibility |
| :--- | :--- |
| `flake.nix` | Pins `nixpkgs/nixos-26.11` + `home-manager/release-26.11` independently of `green-infra`'s root `nixos-24.11` flake; enforces `spec-parity` & `blade-ctl-tests` |
| `system/` | Single source of truth for `/etc/sysctl.d/`, `/etc/udev/rules.d/`, `/etc/tmpfiles.d/`, `/etc/systemd/system/nix-daemon.service.d/`, `manifest.json`, and `generated_spec.rs` |
| `home/` | Standalone Home Manager (`kmosoti@fedora-blade`): LocalSearch/Nautilus `dconf`, `rclone-gdrive.service` (`X-SwitchMethod=keep-old`), symlink-safe weekly `workstation-hygiene.timer`, Cargo/`sccache` |
| `tools/blade-ctl/` | Zero-dependency, `#![forbid(unsafe_code)]` Rust binary (edition 2024; clean on host `rustc 1.100.1` and Nix `rustc 1.99.1`) providing `verify [--online \| --all] [--json]`, `diff`, and zero-disruption `apply` |
| `tools/offload-port/` | Zero-dependency, `#![forbid(unsafe_code)]` Rust `1.100.1` GCP Spot offload FSM (`budget`, `audit`, `plan-launch`, `verify-fsm`, `migrate`) with SQLite `v2` ledger & scoped reaper guardrails |
| `cloud/` | Versioned Cloud-Offload State Machine & Pedantic Observability spec (`offload-fsm-spec.md`, `schema_version = 2`) for the `\$40/mo` GCP Spot envelope |

---

## Online Operations (Zero Reboot, Zero Running-Workload Disruption)

```bash
cd /home/kmosoti/Projects/labs/green-infra/nix/blade-linux-workstation

# 1. Pure Nix evaluation + manifest + spec-parity + Rust unit tests (zero side effects)
nix flake check path:.

# 2. Direct host Rust 1.100.1 test & release build (avoids ancestor green-infra/.cargo/config.toml patch lookup)
rustc --edition 2024 --test -D warnings tools/blade-ctl/src/main.rs -o /data/tmp/blade-ctl-tests && /data/tmp/blade-ctl-tests
rustc --edition 2024 -D warnings -C opt-level=z -C lto=yes -C codegen-units=1 -C strip=symbols \
  --crate-name blade_ctl tools/blade-ctl/src/main.rs -o /data/cargo-target/release/blade-ctl

# 3. Read-only online drift audit (default: --online; add --json for FabricO11y, or --all to include deferred items)
nix run path:.#verify-drift
nix run path:.#verify-drift -- --all

# 4. Preview exact /etc diffs without modifying anything
nix run path:.#apply-system

# 5. Explicitly apply online /etc drop-ins via sudo (zero daemon restarts, zero udevadm trigger, scoped sysctl --load)
nix run path:.#apply-system -- --apply

# 6. Activate standalone Home Manager hermetically (provides nix-env on Fedora RPM Nix,
#    backs up existing regular files with -b hm-backup, and keeps ~/gdrive mounted via X-SwitchMethod=keep-old)
nix run path:.#switch-home

# 7. Sync generated spec.rs after editing system/*.nix
nix build path:.#system-bundle --no-link --print-out-paths \
  | xargs -I{} cp {}/share/blade-linux-workstation/generated_spec.rs tools/blade-ctl/src/spec.rs
```

---

## Deferred / Reboot-Required Procedures (Hold Until Active Workload Finishes)

> **DO NOT run any procedure in this section while long-running builds, dev servers, or experiments are active.** These steps require quiescing `/data`, restarting system daemons, or rebooting.

1. **LUKS2 Inline AES-NI Workqueue Bypass & `/etc/fstab` `noatime`:**
   - Persist LUKS2 flags (`cryptsetup refresh --persistent --perf-no_read_workqueue --perf-no_write_workqueue` on `luks-ac115b34-e7cb-4c76-ae1f-520630e4856a` and `data`).
   - Add `noatime,discard=async` to `/` and `/home` in `/etc/fstab`.
   - Apply `/etc/nix/nix.conf` (`max-jobs = 4`, `cores = 2`, GCS Nix substituter) and restart `nix-daemon.service` when no Nix builds are running.
2. **`/data` (`nvme1n1` WD Black SN750) Conversion → Native 4Kn + LUKS2 (4K) + Btrfs:**
   - Quiesce all services touching `/data` and `/nix`, stage persistent data to `/home` (or external SSD), verify checksums, run `nvme format` to 4Kn (`4096B`), recreate LUKS2 (`--sector-size 4096`, `allow-discards`, `no_read/write_workqueue`), format Btrfs (`@data`, `@nix`, `@cache`, `compress=zstd:1,noatime,discard=async`, `chattr +C` on `/data/oci-bundles` & SQLite dirs), restore, and update `/etc/fstab` + `/etc/crypttab`.
3. **Fedora 45 Offline Upgrade & Stable Linux Kernel `7.4.1+`:**
   - Take a read-only Btrfs snapshot of `/` (`subvol=root`).
   - Run `sudo dnf upgrade --refresh` → `sudo dnf system-upgrade download --releasever=45` → `sudo dnf5 offline reboot` (validating RPM 6.1 third-party/COPR keys and `akmod-nvidia`).
   - Adopt stable **Linux `7.4.1+`** via routine `dnf upgrade` once released in late December 2026 (skip `7.4-rc`).
4. **Verify Full Convergence Post-Maintenance:**
   - Run `nix run path:.#verify-drift -- --all` (expect `ONLINE(drift=0)` and `DEFERRED(drift=0)`).

## Backlog
- **Agent Cgroup v2 Redesign:** Properly isolated, non-throttling cgroup hierarchy for multi-project agentic workloads (previous novice `app.slice` 22 GiB cap and `agent*.slice` removed).
- **NixOS 26.11+ OS Migration:** Deferred while Fedora 45 + stable Linux `7.4.1+` serves as primary workstation OS; all `home/` and `system/` modules here port directly to a future `nixosConfigurations.blade` output.
