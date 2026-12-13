# Declarative block-layer, NVMe, and transparent hugepage configuration
{
  nvmeReadaheadUdev = ''
    # Managed by blade-linux-workstation
    # Avoid 4 MB throughput-performance read amplification on random NVMe workloads
    ACTION=="add|change", KERNEL=="nvme[0-9]*n[0-9]*", ATTR{queue/read_ahead_kb}="256"
    ACTION=="add|change", KERNEL=="dm-[0-9]*", ATTR{queue/read_ahead_kb}="256"
  '';

  thpShmemTmpfiles = ''
    # Managed by blade-linux-workstation
    # Allow Wayland/Chromium/tmpfs buffers to opt into 2 MB hugepages via madvise
    w /sys/kernel/mm/transparent_hugepage/shmem_enabled - - - - advise
  '';

  # Online zero-disruption storage invariants
  online = {
    readAheadKb = "256";
    thpShmem = "advise";
  };

  # Reboot/maintenance-deferred storage invariants (checked only with `blade-ctl verify --all`)
  deferred = {
    fstabNoAtimeMounts = [ "/" "/home" ];
    dataMount = "/data";
    dataTargetFstype = "btrfs";
    dataBlockDevice = "nvme1n1";
    dataTargetSectorBytes = "4096";
  };
}
