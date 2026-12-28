{ config, lib, pkgs, ... }:

let
  cfg = config.services.nomos.siliconGovernor;

  governorPolicyJson = builtins.toJSON {
    default_phase = cfg.defaultPhase;
    smu_pm_table_version = cfg.smuPmTableVersion;
    amd_pstate_epp = cfg.amdPstateEpp;
    epp_enforcement_interval_secs = cfg.eppEnforcementIntervalSecs;
    require_performance_epp = cfg.requirePerformanceEpp;
    min_sm_clock_mhz = cfg.minSmClockMhz;
    max_sm_clock_mhz = cfg.maxSmClockMhz;
    prefill_sm_clock_mhz = cfg.prefillSmClockMhz;
    decode_knee_sm_clock_mhz = cfg.decodeKneeSmClockMhz;
    hybrid_moe_sm_clock_mhz = cfg.hybridMoeSmClockMhz;
    clock_ratchet_step_mhz = cfg.clockRatchetStepMhz;
    peak_mclk_mhz = cfg.peakMclkMhz;
    base_fclk_mhz = cfg.baseFclkMhz;
    hybrid_fclk_mhz = cfg.hybridFclkMhz;
    prefill_stapm_mw = cfg.stapmLimitsMw.prefill;
    decode_knee_stapm_mw = cfg.stapmLimitsMw.decodeKnee;
    hybrid_moe_stapm_mw = cfg.stapmLimitsMw.hybridMoe;
    quarantine_fault_threshold = cfg.quarantineFaultThreshold;
  };

  amdPstateEppUdevRule = lib.optionalString (cfg.amdPstateEpp != null) ''
    ACTION=="add|online", SUBSYSTEM=="cpu", TEST=="cpufreq/energy_performance_preference", ATTR{cpufreq/energy_performance_preference}="${cfg.amdPstateEpp}"
  '';

  amdPstateEppGuardScript = pkgs.writeShellScript "nomos-amd-pstate-epp-guard" ''
    set -euo pipefail
    if [ -e /run/nomos/epp-lease.lock ]; then
      exit 0
    fi
    target="${if cfg.amdPstateEpp != null then cfg.amdPstateEpp else ""}"
    found=0
    for epp_path in /sys/devices/system/cpu/cpufreq/policy*/energy_performance_preference; do
      if [ ! -e "$epp_path" ]; then
        continue
      fi
      found=1
      printf '%s\n' "$target" > "$epp_path"
      actual="$(${pkgs.coreutils}/bin/tr -d '\r\n' < "$epp_path")"
      if [ "$actual" != "$target" ]; then
        echo "nomos-amd-pstate-epp-guard: $epp_path reported '$actual', expected '$target'" >&2
        exit 1
      fi
    done
    if [ "$found" -eq 0 ]; then
      echo "nomos-amd-pstate-epp-guard: no cpufreq energy_performance_preference sysfs nodes present" >&2
    fi
  '';
in
{
  options.services.nomos.siliconGovernor = {
    enable = lib.mkEnableOption "Nomos Phase-Aware Silicon Governor host configuration (ADR 0039)";

    defaultPhase = lib.mkOption {
      type = lib.types.enum [ "prefill" "decode-knee" "hybrid-moe" ];
      default = "decode-knee";
      description = "Initial GPU DVFS and Ryzen SMU execution phase.";
    };

    smuPmTableVersion = lib.mkOption {
      type = lib.types.str;
      default = "0x00400005";
      description = "Expected ryzen_smu_drv pm_table ABI version header (0x00400005 for Cezanne).";
    };

    loadRyzenSmuModule = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = "Load the out-of-tree ryzen_smu kernel module at stage-2 boot when installed on Cezanne hosts.";
    };

    cpuFreqGovernor = lib.mkOption {
      type = lib.types.nullOr (lib.types.enum [ "performance" "schedutil" "ondemand" "powersave" ]);
      default = null;
      description = "Optional Linux cpufreq governor applied via powerManagement.cpuFreqGovernor.";
    };

    amdPstateEpp = lib.mkOption {
      type = lib.types.nullOr (lib.types.enum [
        "default"
        "performance"
        "balance_performance"
        "balance_power"
        "power"
      ]);
      default = "performance";
      description = ''
        AMD P-State Energy Performance Preference locked on every CPU policy via
        udev and a boot-time systemd oneshot guard. Pinning "performance" prevents
        Cezanne Infinity Fabric sleep from dropping PCIe H2D bandwidth from
        6.67 GB/s to 4.45 GB/s. Set to null to disable.
      '';
    };

    eppEnforcementIntervalSecs = lib.mkOption {
      type = lib.types.nullOr lib.types.ints.positive;
      default = 60;
      description = ''
        Periodic re-enforcement interval (in seconds) for nomos-amd-pstate-epp-guard
        to recover "performance" EPP after transient benchmark lease EXIT traps,
        CPU hotplug, or suspend/resume cycles. Skips silently while
        /run/nomos/epp-lease.lock is held. Set to null to run once at boot.
      '';
    };

    requirePerformanceEpp = lib.mkOption {
      type = lib.types.bool;
      default = true;
      description = ''
        Fail NixOS evaluation unless amdPstateEpp is pinned to "performance",
        preventing balance_performance PCIe H2D regressions on edge GPU cells.
      '';
    };

    minSmClockMhz = lib.mkOption {
      type = lib.types.ints.positive;
      default = 900;
      description = "Initial GPU SM minimum clock floor in MHz.";
    };

    maxSmClockMhz = lib.mkOption {
      type = lib.types.ints.positive;
      default = 1695;
      description = "Hard upper GPU SM clock ceiling in MHz.";
    };

    prefillSmClockMhz = lib.mkOption {
      type = lib.types.ints.positive;
      default = 1500;
      description = "Target GPU SM clock during compute-bound Prefill phase in MHz.";
    };

    decodeKneeSmClockMhz = lib.mkOption {
      type = lib.types.ints.positive;
      default = 1050;
      description = "Target GPU SM clock at the memory-bandwidth DecodeKnee in MHz.";
    };

    hybridMoeSmClockMhz = lib.mkOption {
      type = lib.types.ints.positive;
      default = 1140;
      description = "Target GPU SM clock during HybridMoE CPU+GPU co-execution in MHz.";
    };

    clockRatchetStepMhz = lib.mkOption {
      type = lib.types.ints.positive;
      default = 45;
      description = "Monotonic GPU SM clock-floor ratchet increment in MHz applied on hardware-health faults.";
    };

    peakMclkMhz = lib.mkOption {
      type = lib.types.ints.positive;
      default = 6000;
      description = "Peak GDDR6 memory clock (MCLK) target in MHz.";
    };

    baseFclkMhz = lib.mkOption {
      type = lib.types.ints.positive;
      default = 1200;
      description = "Baseline Ryzen Infinity Fabric clock (FCLK) target in MHz.";
    };

    hybridFclkMhz = lib.mkOption {
      type = lib.types.ints.positive;
      default = 1600;
      description = "1:1:1 Ryzen Infinity Fabric clock (FCLK) target during HybridMoE in MHz.";
    };

    quarantineFaultThreshold = lib.mkOption {
      type = lib.types.ints.positive;
      default = 3;
      description = "Cumulative silicon-health fault count triggering Quarantined Variance escalation.";
    };

    stapmLimitsMw = {
      prefill = lib.mkOption {
        type = lib.types.ints.positive;
        default = 35000;
        description = "Ryzen STAPM power limit during Prefill in milliwatts.";
      };

      decodeKnee = lib.mkOption {
        type = lib.types.ints.positive;
        default = 25000;
        description = "Ryzen STAPM power limit during DecodeKnee in milliwatts.";
      };

      hybridMoe = lib.mkOption {
        type = lib.types.ints.positive;
        default = 45000;
        description = "Ryzen STAPM power limit during HybridMoE in milliwatts.";
      };
    };
  };

  config = lib.mkIf cfg.enable {
    assertions = [
      {
        assertion = cfg.minSmClockMhz <= cfg.maxSmClockMhz;
        message = "services.nomos.siliconGovernor.minSmClockMhz must be <= maxSmClockMhz.";
      }
      {
        assertion =
          cfg.prefillSmClockMhz >= cfg.minSmClockMhz
          && cfg.prefillSmClockMhz <= cfg.maxSmClockMhz;
        message = "services.nomos.siliconGovernor.prefillSmClockMhz must lie within [minSmClockMhz, maxSmClockMhz].";
      }
      {
        assertion =
          cfg.decodeKneeSmClockMhz >= cfg.minSmClockMhz
          && cfg.decodeKneeSmClockMhz <= cfg.maxSmClockMhz;
        message = "services.nomos.siliconGovernor.decodeKneeSmClockMhz must lie within [minSmClockMhz, maxSmClockMhz].";
      }
      {
        assertion =
          cfg.hybridMoeSmClockMhz >= cfg.minSmClockMhz
          && cfg.hybridMoeSmClockMhz <= cfg.maxSmClockMhz;
        message = "services.nomos.siliconGovernor.hybridMoeSmClockMhz must lie within [minSmClockMhz, maxSmClockMhz].";
      }
      {
        assertion = cfg.clockRatchetStepMhz >= 45;
        message = "services.nomos.siliconGovernor.clockRatchetStepMhz must be >= 45 MHz (ADR 0039).";
      }
      {
        assertion = cfg.smuPmTableVersion == "0x00400005";
        message = "services.nomos.siliconGovernor.smuPmTableVersion must match Cezanne 0x00400005 ABI (ADR 0039).";
      }
      {
        assertion = !cfg.requirePerformanceEpp || cfg.amdPstateEpp == "performance";
        message = "services.nomos.siliconGovernor.amdPstateEpp must be \"performance\" when requirePerformanceEpp is enabled (prevents Cezanne PCIe H2D drop from 6.67 GB/s to 4.45 GB/s).";
      }
    ];

    boot.kernelModules = lib.optional cfg.loadRyzenSmuModule "ryzen_smu";

    powerManagement.cpuFreqGovernor = lib.mkIf (cfg.cpuFreqGovernor != null) (
      lib.mkDefault cfg.cpuFreqGovernor
    );

    services.udev.extraRules = lib.mkIf (cfg.amdPstateEpp != null) amdPstateEppUdevRule;

    environment.etc."nomos/silicon-governor.json".text = governorPolicyJson + "\n";

    systemd.slices.nomos-silicon-governor = {
      description = "Nomos Phase-Aware Silicon Governor Resource Slice";
      sliceConfig = {
        CPUAccounting = true;
        MemoryAccounting = true;
        IOAccounting = true;
        TasksAccounting = true;
        MemoryMax = "64M";
        TasksMax = 32;
      };
    };

    systemd.services.nomos-amd-pstate-epp-guard = lib.mkIf (cfg.amdPstateEpp != null) {
      description = "Nomos AMD P-State EPP Fabric Guard";
      wantedBy = [ "multi-user.target" ];
      after = [ "systemd-udev-settle.service" ];
      serviceConfig = {
        Type = "oneshot";
        Slice = "nomos-silicon-governor.slice";
        ExecStart = amdPstateEppGuardScript;
      } // lib.optionalAttrs (cfg.eppEnforcementIntervalSecs == null) {
        RemainAfterExit = true;
      };
    };

    systemd.timers.nomos-amd-pstate-epp-guard = lib.mkIf (
      cfg.amdPstateEpp != null && cfg.eppEnforcementIntervalSecs != null
    ) {
      description = "Periodic Nomos AMD P-State EPP Drift Guard";
      wantedBy = [ "timers.target" ];
      timerConfig = {
        OnBootSec = "60s";
        OnUnitActiveSec = "${toString cfg.eppEnforcementIntervalSecs}s";
        AccuracySec = "5s";
        Unit = "nomos-amd-pstate-epp-guard.service";
      };
    };
  };
}
