# Fedora 44 NVIDIA driver and CUDA toolkit maintenance

This procedure pins RPM Fusion's NVIDIA driver 620.70.06 and NVIDIA's toolkit-only CUDA 13.5.0. It targets Fedora 44 x86_64 booted into `7.2.13-200.fc44.x86_64` with the RPM Fusion 615.78.08 driver. It keeps the existing kernel selection and Secure Boot configuration. The previous kernel `7.2.9-201.fc44.x86_64`, its original initramfs, and the complete R615 rollback set provide a recovery path. NVIDIA pairs CUDA 13.5 with R620. [CUDA Toolkit release notes](https://docs.nvidia.com/cuda/cuda-toolkit-release-notes/#cuda-driver)

## Stage and verify

From the repository root, as the desktop user:

```sh
stage="$HOME/.cache/violet/fedora-44-r620-cu135"
./workflow/run-cpu -- ./workflow/fedora/stage "$stage"
```

The stage command verifies every RPM against the SHA-256 manifests and the expected package signing key. RPM Fusion's Fedora 44 nonfree release key is already installed by `rpmfusion-nonfree-release`. NVIDIA's Fedora 44 repository advertises key `129994480EC63D2789BC98E490DFED2F73CD9B30`. The RPM Fusion rollback mirror is a byte source whose RPM signatures and SHA-256 hashes must both match. [RPM Fusion keys](https://rpmfusion.org/keys) · [NVIDIA Fedora 44 RPM repository](https://developer.download.nvidia.com/compute/cuda/repos/fedora44/x86_64/)

The driver manifest contains both installed architectures of the CUDA and graphics libraries. The 620.70.06 `nvidia-settings` RPM uses package release `-2.fc44`. The toolkit manifest contains the 64-package dependency closure for `cuda-toolkit-13-5-13.5.0-1.x86_64`, including the compiler and development libraries. The separate `toolkit.repo` documents the selection used to resolve this list. Both installation transactions are resolved from local RPMs with all network repositories disabled. The compiler tree printed by the stage command supports native compile and link without changing the RPM database.

An administrator can preview the exact two transactions. The read-only plans on the target workstation showed 12 upgrades and 64 installs respectively:

```sh
dnf5 --disable-repo='*' --setopt=localpkg_gpgcheck=1 \
  --setopt=install_weak_deps=False --assumeno install "$stage"/driver-new/*.rpm
dnf5 --disable-repo='*' --setopt=localpkg_gpgcheck=1 \
  --setopt=install_weak_deps=False --assumeno install "$stage"/toolkit/*.rpm
```

## Choose the desktop update path

A desktop-initiated DNF transaction may already be downloaded. Inspect `sudo dnf5 offline status` before approval. On this host the initial plan was in state `download-complete`, with 518 action rows and 260 cached RPMs, including the 7.3.4 kernel and R620 driver. It had no `/system-update` trigger.

- To perform the pinned driver-only change first, obtain approval for DNF to invalidate the downloaded desktop plan. Supply `--accept-offline-invalidation` to the driver command. The command saves the original plan and available RPMs to `/root/violet-fedora44-r620/prior-offline`, together with checksums. The snapshot is published once all files are copied and checksummed. If installation is cancelled, retry with the same approval while the pending plan and saved checksums still match. The prior DNF plan assumes the earlier RPM database, so resolve a fresh desktop update after maintenance.
- To apply the existing full desktop update, leave it queued until the separate reboot window and use its existing desktop update control or `sudo dnf5 offline reboot` during that window. After the update, read back the actual booted kernel, loaded driver, on-disk module version and MOK. Revalidate the toolkit transaction against that system before invoking the toolkit action on its own. The pinned driver command below requires the pre-update kernel and driver. [DNF offline commands](https://dnf5.readthedocs.io/en/latest/commands/offline.8.html)

## Apply the pinned pair

Close GPU compute work before changing the driver userspace libraries. Keep the current session available for verification and schedule any reboot separately. Run the following from the repository root when the workstation owner has authorized the driver change:

```sh
sudo ./workflow/fedora/maintain driver "$stage"
sudo ./workflow/fedora/maintain toolkit "$stage"
```

Where a pending downloaded desktop transaction will be invalidated, add `--accept-offline-invalidation` to the driver command as approved in the previous section. If Secure Boot validation fails, inspect the existing MOK enrollment using `sudo mokutil --test-key /etc/pki/akmods/certs/public_key.der` and the installed akmods guide in `/usr/share/doc/akmods/README.secureboot` before continuing.

The driver action checks the currently enrolled certificate against the prior modules and preserves both initramfs images and the local signed-module RPMs. After upgrading the userspace and akmod RPMs, it builds the module for the pinned kernel and verifies version, kernel ABI string, signer and certificate serial across NVIDIA's five modules. It then builds a fresh initramfs for the current kernel, verifies any NVIDIA module previously included, and checks the default boot entry. The toolkit action checks that the verified R620 module is present before installing the pinned NVIDIA toolkit closure. The loaded driver will still be R615 until reboot, so run CUDA programs after reboot and check:

```sh
uname -r
mokutil --sb-state
cat /sys/module/nvidia/version
modinfo -F version nvidia
modinfo -F signer nvidia
nvidia-smi --query-gpu=name,driver_version --format=csv
/usr/local/cuda-13.5/bin/nvcc --version
```

Live compute acceptance comes from Violet's CUDA experiments. If CUDA 13.5 produces a reproduced compatibility failure for the workload, stage and verify a separate toolkit-only closure rooted at `cuda-toolkit-13-4-13.4.3-1.x86_64`. Select its versioned compiler path explicitly and repeat the same probe and workload. [CUDA 13.4.3 release notes](https://docs.nvidia.com/cuda/archive/13.4.3/cuda-toolkit-release-notes/)

## Install the GPU worker helper

The GPU worker needs its root-owned cgroup helper as well as the driver and toolkit. From the Violet directory, install the helper for the desktop account before running X-00.

```sh
sudo ./workflow/gpu-host/install "$(id -u)"
```

For a private CUDA 13.5 installation, set `toolkit` to the verified SDK root printed by the stage command and create the default user-owned link.

```sh
mkdir -p "$HOME/.cache/violet"
ln -s "$toolkit" "$HOME/.cache/violet/cuda-13.5"
./workflow/qualify-gpu X-00 --ensure
```

The helper accepts 512, 768, 1,792 and 3,584 MiB from the designated service. Its sudo rule applies to those exact commands and skips PAM session creation so Fedora keeps the helper in Violet’s cgroup. Pre-existing desktop update queues can be preserved by using the private CUDA SDK printed by the stage command. It enables the device-memory controller on the ancestors of that service and logs each addition to the system journal. Other services receive the controller's default limits. Ancestor controller flags can outlive the job until the next boot. Only Violet's leaf gets the numeric hard limit and it reserves zero GPU memory. To stop runs, use the worker's [stop procedure](../README.md). To retire the helper, remove the Violet-specific sudoers entry `/etc/sudoers.d/violet-gpu-limit` and installed file `/usr/local/libexec/violet-gpu-limit` during maintenance.

## Restore the previous driver

Run `sudo ./workflow/fedora/maintain rollback-driver` from the repository root. This downgrades the 12 RPM Fusion packages, reinstalls the checksum-pinned host-produced R615 kmod RPM if either supported kernel needs it, checks module identity, and restores the original initramfs images. If graphical access is unavailable, select the retained kernel from the boot menu and use a text console for rollback. Verify the loaded driver and desktop after the next authorized boot.

If the toolkit must also be removed, identify its installation transaction with `dnf5 history list --contains-pkgs=cuda-toolkit-13-5`. Preview `sudo dnf5 --assumeno history undo TRANSACTION_ID` and verify the changes are limited to the toolkit closure before applying the undo. [DNF transaction history](https://dnf5.readthedocs.io/en/stable/commands/history.8.html)
