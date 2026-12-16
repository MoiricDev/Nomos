{ config, lib, ... }:

let
  cfg = config.services.nomos.siliconGovernor;

  governorPolicyJson = builtins.toJSON {
    default_phase = cfg.defaultPhase;
    smu_pm_table_version = cfg.smuPmTableVersion;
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
    ];

    boot.kernelModules = lib.optional cfg.loadRyzenSmuModule "ryzen_smu";

    powerManagement.cpuFreqGovernor = lib.mkIf (cfg.cpuFreqGovernor != null) (
      lib.mkDefault cfg.cpuFreqGovernor
    );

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
  };
}
