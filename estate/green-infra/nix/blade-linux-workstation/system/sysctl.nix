# Declarative kernel sysctl configuration for fedora-blade (stationary AC workstation)
# Hardware: Intel i7-10750H (6C/12T), 32 GiB RAM + 15.6 GiB zstd zram0, 2x 500 GB NVMe
{
  workstationHygiene = ''
    # Managed by blade-linux-workstation (green-infra/nix/blade-linux-workstation)

    # Queueing & high-BDP WAN / WireGuard throughput (GCS offload cache, Tailscale)
    net.core.default_qdisc = fq
    net.ipv4.tcp_congestion_control = bbr
    net.core.rmem_max = 16777216
    net.core.wmem_max = 16777216
    net.ipv4.tcp_rmem = 4096 131072 16777216
    net.ipv4.tcp_wmem = 4096 65536 16777216
    net.ipv4.tcp_mtu_probing = 1

    # Virtual Memory tuned for 32 GiB RAM + 15.6 GiB zstd zram (zero disk swap)
    # Prefer compressing cold anon pages in RAM over evicting NVMe+LUKS page cache
    vm.swappiness = 180
    vm.page-cluster = 0
    vm.vfs_cache_pressure = 50
    vm.watermark_scale_factor = 125
    vm.dirty_background_ratio = 5
    vm.dirty_ratio = 15
    vm.max_map_count = 1048576
  '';

  inotify = ''
    # Managed by blade-linux-workstation
    fs.inotify.max_user_instances = 1024
    fs.inotify.max_user_watches = 524288
  '';

  # Online kernel invariants (single source of truth for manifest.json & blade-ctl/src/spec.rs)
  invariants = [
    { key = "net.core.default_qdisc"; value = "fq"; }
    { key = "net.ipv4.tcp_congestion_control"; value = "bbr"; }
    { key = "net.core.rmem_max"; value = "16777216"; }
    { key = "net.core.wmem_max"; value = "16777216"; }
    { key = "net.ipv4.tcp_rmem"; value = "4096 131072 16777216"; }
    { key = "net.ipv4.tcp_wmem"; value = "4096 65536 16777216"; }
    { key = "net.ipv4.tcp_mtu_probing"; value = "1"; }
    { key = "vm.swappiness"; value = "180"; }
    { key = "vm.page-cluster"; value = "0"; }
    { key = "vm.vfs_cache_pressure"; value = "50"; }
    { key = "vm.watermark_scale_factor"; value = "125"; }
    { key = "vm.dirty_background_ratio"; value = "5"; }
    { key = "vm.dirty_ratio"; value = "15"; }
    { key = "vm.max_map_count"; value = "1048576"; }
    { key = "fs.inotify.max_user_instances"; value = "1024"; }
    { key = "fs.inotify.max_user_watches"; value = "524288"; }
  ];
}
