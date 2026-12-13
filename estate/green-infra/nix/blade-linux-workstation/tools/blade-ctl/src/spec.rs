//! AUTO-GENERATED FROM `system/{sysctl,storage,daemons}.nix` — DO NOT EDIT BY HAND.
//! Enforced byte-identical by `nix flake check` (`spec-parity`).
//! Zero heap allocations; all invariant tables live in `.rodata`.

pub const SYSCTL_INVARIANTS: &[(&str, &str)] = &[
    ("net.core.default_qdisc", "fq"),
    ("net.ipv4.tcp_congestion_control", "bbr"),
    ("net.core.rmem_max", "16777216"),
    ("net.core.wmem_max", "16777216"),
    ("net.ipv4.tcp_rmem", "4096 131072 16777216"),
    ("net.ipv4.tcp_wmem", "4096 65536 16777216"),
    ("net.ipv4.tcp_mtu_probing", "1"),
    ("vm.swappiness", "180"),
    ("vm.page-cluster", "0"),
    ("vm.vfs_cache_pressure", "50"),
    ("vm.watermark_scale_factor", "125"),
    ("vm.dirty_background_ratio", "5"),
    ("vm.dirty_ratio", "15"),
    ("vm.max_map_count", "1048576"),
    ("fs.inotify.max_user_instances", "1024"),
    ("fs.inotify.max_user_watches", "524288"),
];

pub const EXPECTED_READ_AHEAD_KB: &str = "256";
pub const EXPECTED_THP_SHMEM: &str = "advise";
pub const EXPECTED_TUNED_PROFILE: &str = "balanced";
pub const EXPECTED_APP_SLICE_MEM_HIGH: &str = "infinity";
pub const EXPECTED_RCLONE_SERVICE: &str = "rclone-gdrive.service";

pub const ENABLED_SYSTEM_UNITS: &[&str] = &[
    "fstrim.timer",
    "thermald.service",
    "nvidia-powerd.service",
    "systemd-oomd.service",
];

pub const DISABLED_SYSTEM_UNITS: &[&str] = &[
    "plocate-updatedb.timer",
];

pub const NIX_DAEMON_DROPIN_PATH: &str = "/etc/systemd/system/nix-daemon.service.d/workstation.conf";
pub const NIX_DAEMON_DROPIN_CONTENT: &str = "# Managed by blade-linux-workstation\n# Keep background Nix daemon builds from starving interactive desktop I/O & UI\n[Service]\nNice=15\nCPUWeight=25\nIOWeight=20\nMemoryHigh=16G\n";

pub const MANAGED_SYSTEM_FILES: &[&str] = &[
    "etc/sysctl.d/90-workstation-hygiene.conf",
    "etc/sysctl.d/91-inotify.conf",
    "etc/udev/rules.d/60-nvme-readahead.rules",
    "etc/tmpfiles.d/thp-shmem.conf",
    "etc/systemd/system/nix-daemon.service.d/workstation.conf",
];

// Reboot/maintenance-deferred invariants (evaluated only under `verify --all`)
pub const DEFERRED_FSTAB_NOATIME_MOUNTS: &[&str] = &[
    "/",
    "/home",
];
pub const DEFERRED_DATA_MOUNT: &str = "/data";
pub const DEFERRED_DATA_FSTYPE: &str = "btrfs";
pub const DEFERRED_DATA_BLOCK_DEV: &str = "nvme1n1";
pub const DEFERRED_DATA_SECTOR_BYTES: &str = "4096";
pub const DEFERRED_FEDORA_VERSION: &str = "45";
pub const DEFERRED_MIN_KERNEL: &str = "7.4.1";
