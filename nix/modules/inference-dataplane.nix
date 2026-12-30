{ config, lib, pkgs, ... }:

let
  cfg = config.services.nomos.inferenceDataplane;

  normalizedMountPath =
    if cfg.dataplaneMountPath == "/" then
      "/"
    else
      lib.removeSuffix "/" cfg.dataplaneMountPath;

  matchingMounts =
    let
      fsList = lib.mapAttrsToList (mountPoint: fs: {
        mountPoint = if mountPoint == "/" then "/" else lib.removeSuffix "/" mountPoint;
        fsType = fs.fsType or "";
      }) config.fileSystems;

      isPrefixOfMount = m:
        m.mountPoint == "/"
        || m.mountPoint == normalizedMountPath
        || lib.hasPrefix "${m.mountPoint}/" normalizedMountPath;

      matches = builtins.filter isPrefixOfMount (
        lib.mapAttrsToList (mountPoint: fs: {
          mountPoint = if mountPoint == "/" then "/" else lib.removeSuffix "/" mountPoint;
          fsType = fs.fsType or "";
          options = fs.options or [ ];
        }) config.fileSystems
      );
    in
    lib.sort (a: b: builtins.stringLength a.mountPoint > builtins.stringLength b.mountPoint) matches;

  backingMount = if matchingMounts == [ ] then null else builtins.head matchingMounts;

  nvmeBaseRule = ''
    # Linux 7.3 blk-mq defaults NVMe queue/scheduler to "none".
    ACTION=="add|change", KERNEL=="nvme[0-9]*n[0-9]*", SUBSYSTEM=="block", ENV{DEVTYPE}=="disk", ATTR{queue/add_random}="0", ATTR{queue/read_ahead_kb}="${toString cfg.nvmeReadAheadKb}"
  '';

  gcePdTimeoutRule = ''
    # Virtualized GCE Persistent Disk / Hyperdisk NVMe (nvme_card-pd) requires
    # long io_timeout and must not use IORING_SETUP_IOPOLL busy-polling.
    ACTION=="add|change", KERNEL=="nvme[0-9]*n[0-9]*", SUBSYSTEM=="block", ENV{DEVTYPE}=="disk", ATTRS{model}=="nvme_card-pd", ATTR{queue/io_timeout}="4294967295"
  '';

  nvmeSchedulerRule = lib.optionalString cfg.nvmeSchedulerNone ''
    ACTION=="add|change", KERNEL=="nvme[0-9]*n[0-9]*", SUBSYSTEM=="block", ENV{DEVTYPE}=="disk", ATTR{queue/scheduler}="none"
  '';

  ngCharRule = lib.optionalString (cfg.exposeNgCharGroup != null) ''
    ACTION=="add|change", KERNEL=="ng[0-9]*n[0-9]*", SUBSYSTEM=="nvme-generic", GROUP="${cfg.exposeNgCharGroup}", MODE="0440"
  '';

  udevRules = lib.concatStringsSep "\n" (
    lib.filter (rule: rule != "") [
      (lib.removeSuffix "\n" nvmeBaseRule)
      (lib.removeSuffix "\n" gcePdTimeoutRule)
      (lib.removeSuffix "\n" nvmeSchedulerRule)
      (lib.removeSuffix "\n" ngCharRule)
    ]
  );

  hugepageReserveScript = pkgs.writeShellScript "nomos-inference-hugepages-reserve" ''
    set -euo pipefail
    target=${toString cfg.hugepages2MiB}
    hp_path="/sys/kernel/mm/hugepages/hugepages-2048kB/nr_hugepages"

    if [ ! -w "$hp_path" ]; then
      echo "nomos-inference-hugepages: $hp_path is not writable" >&2
      exit 1
    fi

    ${pkgs.coreutils}/bin/sync
    printf '3\n' > /proc/sys/vm/drop_caches
    printf '1\n' > /proc/sys/vm/compact_memory
    printf '%s\n' "$target" > "$hp_path"

    actual="$(${pkgs.coreutils}/bin/cat "$hp_path")"
    if [ "$actual" != "$target" ]; then
      echo "nomos-inference-hugepages: requested $target x 2MiB hugepages, kernel allocated $actual" >&2
      exit 1
    fi
  '';

  hugepageReleaseScript = pkgs.writeShellScript "nomos-inference-hugepages-release" ''
    set -euo pipefail
    hp_path="/sys/kernel/mm/hugepages/hugepages-2048kB/nr_hugepages"
    if [ -w "$hp_path" ]; then
      printf '0\n' > "$hp_path"
    fi
  '';
in
{
  options.services.nomos.inferenceDataplane = {
    enable = lib.mkEnableOption "Nomos zero-copy inference dataplane host configuration (ADR 0034)";

    hugepages2MiB = lib.mkOption {
      type = lib.types.ints.unsigned;
      default = 0;
      description = "Number of static 2 MiB hugepages to reserve via compacted oneshot service. Set to 0 to skip reservation at boot.";
    };

    nvmeSchedulerNone = lib.mkOption {
      type = lib.types.bool;
      default = true;
      description = "Pin NVMe block device I/O schedulers to none via udev rules.";
    };

    nvmeReadAheadKb = lib.mkOption {
      type = lib.types.ints.unsigned;
      default = 0;
      description = "NVMe block device queue/read_ahead_kb value configured via udev rules.";
    };

    exposeNgCharGroup = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = "inference";
      description = "System group granted read-only (0440) access to /dev/ng* NVMe generic character namespace devices, or null to disable.";
    };

    cpuAffinity = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = null;
      example = "0-7";
      description = "Optional systemd AllowedCPUs list applied to nomos-inference.slice.";
    };

    enableRealtimePriority = lib.mkOption {
      type = lib.types.bool;
      default = true;
      description = "Grant LimitRTPRIO=99 to systemd services and PAM rtprio 99 to the dataplane group.";
    };

    dataplaneMountPath = lib.mkOption {
      type = lib.types.str;
      default = "/var/lib/nomos/dataplane";
      description = "Mount path holding weight files, KV-cache spill slabs, or FIEMAP passthrough targets.";
    };

    expectedFilesystemType = lib.mkOption {
      type = lib.types.enum [ "ext4" "xfs" "raw-namespace" ];
      default = "ext4";
      description = "Expected non-CoW dataplane storage backend (ext4, xfs, or raw-namespace); btrfs is rejected by ADR 0034.";
    };

    nvmeDeviceClass = lib.mkOption {
      type = lib.types.enum [ "physical-nvme" "gce-local-ssd" "gce-pd-nvme" "virtio-scsi" ];
      default = "physical-nvme";
      description = "NVMe/block transport class governing whether io_uring IOPOLL is permitted (forbidden on nvme_card-pd and virtio-scsi).";
    };
  };

  config = lib.mkIf cfg.enable {
    assertions = [
      {
        assertion = cfg.expectedFilesystemType != "btrfs";
        message = "services.nomos.inferenceDataplane.expectedFilesystemType rejects btrfs (ADR 0034).";
      }
      {
        assertion =
          backingMount == null
          || !(builtins.elem "data=journal" (backingMount.options or [ ]));
        message = "services.nomos.inferenceDataplane rejects deprecated ext4 data=journal mount option (disables delayed allocation and O_DIRECT; slated for removal Jan 2028).";
      }
      {
        assertion =
          cfg.expectedFilesystemType == "raw-namespace"
          || backingMount == null
          || backingMount.fsType != "btrfs";
        message = "services.nomos.inferenceDataplane.dataplaneMountPath (${cfg.dataplaneMountPath}) resolves to a btrfs filesystem (${if backingMount == null then "none" else backingMount.mountPoint}), which violates ADR 0034. Mount an ext4 or xfs volume or select raw-namespace.";
      }
      {
        assertion =
          cfg.expectedFilesystemType == "raw-namespace"
          || backingMount == null
          || backingMount.mountPoint != normalizedMountPath
          || backingMount.fsType == ""
          || backingMount.fsType == "auto"
          || backingMount.fsType == cfg.expectedFilesystemType;
        message = "services.nomos.inferenceDataplane.dataplaneMountPath (${cfg.dataplaneMountPath}) has fsType ${if backingMount == null then "none" else backingMount.fsType}, expected ${cfg.expectedFilesystemType}.";
      }
    ];

    boot.kernelParams = [
      "iommu=pt"
      "transparent_hugepage=madvise"
    ];

    boot.kernel.sysctl = {
      "vm.max_map_count" = lib.mkOverride 900 1048576;
      "kernel.numa_balancing" = lib.mkOverride 900 0;
    };

    services.udev.extraRules = udevRules;

    users.groups = lib.mkIf (cfg.exposeNgCharGroup != null) {
      ${cfg.exposeNgCharGroup} = { };
    };

    security.pam.loginLimits =
      lib.optionals (cfg.exposeNgCharGroup != null) (
        [
          {
            domain = "@${cfg.exposeNgCharGroup}";
            type = "-";
            item = "memlock";
            value = "unlimited";
          }
        ]
        ++ lib.optional cfg.enableRealtimePriority {
          domain = "@${cfg.exposeNgCharGroup}";
          type = "-";
          item = "rtprio";
          value = "99";
        }
      );

    systemd.settings.Manager = {
      DefaultLimitMEMLOCK = lib.mkOverride 900 "infinity";
    } // lib.optionalAttrs cfg.enableRealtimePriority {
      DefaultLimitRTPRIO = lib.mkOverride 900 "99";
    };

    systemd.slices.nomos-inference = {
      description = "Nomos Inference Dataplane Resource Slice";
      sliceConfig = {
        CPUAccounting = true;
        MemoryAccounting = true;
        IOAccounting = true;
        TasksAccounting = true;
        CPUWeight = 1000;
      } // lib.optionalAttrs (cfg.cpuAffinity != null) {
        AllowedCPUs = cfg.cpuAffinity;
      };
    };

    environment.etc."nomos/inference-dataplane.json".text =
      builtins.toJSON {
        dataplane_mount_path = cfg.dataplaneMountPath;
        expected_filesystem_type = cfg.expectedFilesystemType;
        nvme_device_class = cfg.nvmeDeviceClass;
        iopoll_allowed = builtins.elem cfg.nvmeDeviceClass [
          "physical-nvme"
          "gce-local-ssd"
        ];
        rwf_dontcache_enabled = true;
      }
      + "\n";

    systemd.services.nomos-inference-hugepages = lib.mkIf (cfg.hugepages2MiB > 0) {
      description = "Nomos Compacted Static 2 MiB Hugepage Reservation";
      wantedBy = [ "multi-user.target" ];
      after = [ "local-fs.target" ];
      serviceConfig = {
        Type = "oneshot";
        RemainAfterExit = true;
        Slice = "nomos-inference.slice";
        ExecStart = hugepageReserveScript;
        ExecStop = hugepageReleaseScript;
        LimitMEMLOCK = "infinity";
      } // lib.optionalAttrs cfg.enableRealtimePriority {
        LimitRTPRIO = "99";
      };
    };
  };
}
