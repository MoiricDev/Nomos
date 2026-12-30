{ config, lib, pkgs, ... }:

let
  cfg = config.services.nomos.kernelLtsTuning;
  defaultLinux7311 = import ../lib/linux-7-3-11.nix { inherit pkgs; };
  defaultKernelPackages = pkgs.linuxPackagesFor defaultLinux7311;
in
{
  options.services.nomos.kernelLtsTuning = {
    enable = lib.mkEnableOption "Nomos NixOS 26.11 Linux 7.3 LTS kernel and memory/scheduler tuning";

    kernelPackages = lib.mkOption {
      type = lib.types.raw;
      default = defaultKernelPackages;
      description = ''
        Linux kernel package set pinned for Nomos appliances. Defaults to the
        verified Linux 7.3.11 LTS branch instead of NixOS 26.11's Linux 6.18 default.
      '';
    };

    zram = {
      enable = lib.mkOption {
        type = lib.types.bool;
        default = true;
        description = ''
          Enable compressed swap leveraging Linux 7.3's zsmalloc lock-contention
          fix for multi-core freeze/compress throughput on memory-constrained nodes.
        '';
      };

      algorithm = lib.mkOption {
        type = lib.types.enum [ "zstd" "lz4" ];
        default = "zstd";
        description = "Compression algorithm for zramSwap.";
      };

      memoryPercent = lib.mkOption {
        type = lib.types.ints.between 10 100;
        default = 50;
        description = "Percentage of RAM allocated as compressed ZRAM swap capacity.";
      };
    };

    enableMultiVmKsm = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = ''
        Enable Kernel Samepage Merging (benefiting from Linux 7.3's reverse-mapping
        latency fix dropping stalls from ~700 ms to < 2 ms). Keep false on
        single-tenant bare-metal edgeGpuCell hosts to avoid scan noise and side channels.
      '';
    };

    ksmPagesToScan = lib.mkOption {
      type = lib.types.ints.positive;
      default = 256;
      description = "Number of pages scanned per ksmd sleep cycle when enableMultiVmKsm is true.";
    };

    enableArchivalBtrfsDiagnostics = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = ''
        Enable NixOS 26.11 setcap-wrapped programs.compsize and programs.btrfs-heatmap
        for non-dataplane archival Btrfs mounts only (forbidden on inferenceDataplane).
      '';
    };

    schedExt = {
      enable = lib.mkOption {
        type = lib.types.bool;
        default = false;
        description = ''
          Opt-in hook for Linux 7.3 sched_ext BPF sub-schedulers. Disabled by default
          and requires deadman-rollback protection when enabled on remote cells.
        '';
      };

      scheduler = lib.mkOption {
        type = lib.types.enum [ "scx_lavd" "scx_rusty" "scx_bpfland" ];
        default = "scx_lavd";
        description = "Selected sched_ext scheduler name for policy emission.";
      };
    };
  };

  config = lib.mkIf cfg.enable {
    assertions = [
      {
        assertion =
          !(cfg.enableArchivalBtrfsDiagnostics && config.services.nomos.inferenceDataplane.enable);
        message = "services.nomos.kernelLtsTuning.enableArchivalBtrfsDiagnostics must remain false on inferenceDataplane hosts (ADR 0034 forbids btrfs dataplanes).";
      }
      {
        assertion = !cfg.schedExt.enable || config.services.nomos.deadmanRollback.enable;
        message = "services.nomos.kernelLtsTuning.schedExt.enable requires services.nomos.deadmanRollback.enable = true.";
      }
    ];

    boot.kernelPackages = lib.mkOverride 950 cfg.kernelPackages;

    zramSwap = lib.mkIf cfg.zram.enable {
      enable = lib.mkDefault true;
      algorithm = lib.mkDefault cfg.zram.algorithm;
      memoryPercent = lib.mkDefault cfg.zram.memoryPercent;
    };

    boot.kernel.sysctl = {
      "vm.page-cluster" = lib.mkOverride 900 0;
    };

    hardware.ksm = {
      enable = lib.mkDefault cfg.enableMultiVmKsm;
    } // lib.optionalAttrs cfg.enableMultiVmKsm {
      sleep = lib.mkDefault 20;
    };

    systemd.services.nomos-ksm-tune = lib.mkIf cfg.enableMultiVmKsm {
      description = "Nomos KSM page scan rate tuning (Linux 7.3 reverse-mapping fix)";
      wantedBy = [ "multi-user.target" ];
      serviceConfig = {
        Type = "oneshot";
        RemainAfterExit = true;
        ExecStart = pkgs.writeShellScript "nomos-ksm-tune" ''
          set -euo pipefail
          if [ -w /sys/kernel/mm/ksm/pages_to_scan ]; then
            printf '%s\n' "${toString cfg.ksmPagesToScan}" > /sys/kernel/mm/ksm/pages_to_scan
          fi
        '';
      };
    };

    programs.compsize.enable = lib.mkIf cfg.enableArchivalBtrfsDiagnostics (lib.mkDefault true);
    programs.btrfs-heatmap.enable = lib.mkIf cfg.enableArchivalBtrfsDiagnostics (lib.mkDefault true);

    environment.etc."nomos/kernel-lts-policy.json".text =
      builtins.toJSON {
        zram_enable = cfg.zram.enable;
        zram_algorithm = cfg.zram.algorithm;
        zram_memory_percent = cfg.zram.memoryPercent;
        page_cluster = 0;
        multi_vm_ksm = cfg.enableMultiVmKsm;
        ksm_pages_to_scan = cfg.ksmPagesToScan;
        archival_btrfs_diagnostics = cfg.enableArchivalBtrfsDiagnostics;
        sched_ext_enable = cfg.schedExt.enable;
        sched_ext_scheduler = cfg.schedExt.scheduler;
      }
      + "\n";
  };
}
