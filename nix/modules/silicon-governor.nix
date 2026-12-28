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
    battery_care = {
      enable = cfg.batteryCare.enable;
      mode = cfg.batteryCare.mode;
      start_percent = cfg.batteryCare.startPercent;
      end_percent = cfg.batteryCare.endPercent;
      warn_soh_percent = cfg.batteryCare.warnSohPercent;
      battery_name = cfg.batteryCare.batteryName;
    };
  };

  batteryCareScript =
    let
      bc = cfg.batteryCare;
      batDir = "/sys/class/power_supply/${bc.batteryName}";
      smbiosCtl = "${bc.libsmbiosPackage}/bin/smbios-battery-ctl";
    in
    pkgs.writeShellScript "nomos-battery-care" ''
      set -euo pipefail
      bat_dir="${batDir}"
      if [ ! -d "$bat_dir" ]; then
        echo "nomos-battery-care: $bat_dir not present; skipping."
        exit 0
      fi

      applied=0
      # 1. Prefer native Linux 6.12+ power_supply threshold sysfs when exposed.
      if [ -w "$bat_dir/charge_control_end_threshold" ]; then
        if [ "${bc.mode}" = "custom" ]; then
          if [ -w "$bat_dir/charge_types" ]; then
            printf 'Custom\n' > "$bat_dir/charge_types" || true
          fi
          if [ -w "$bat_dir/charge_control_start_threshold" ]; then
            printf '%s\n' "${toString bc.startPercent}" > "$bat_dir/charge_control_start_threshold" || true
          fi
          printf '%s\n' "${toString bc.endPercent}" > "$bat_dir/charge_control_end_threshold" || true
          applied=1
          echo "nomos-battery-care: applied native sysfs custom ${toString bc.startPercent}%-${toString bc.endPercent}% on ${bc.batteryName}."
        elif [ -w "$bat_dir/charge_types" ]; then
          printf 'Long_Life\n' > "$bat_dir/charge_types" || printf 'Standard\n' > "$bat_dir/charge_types" || true
          applied=1
          echo "nomos-battery-care: applied native sysfs ${bc.mode} on ${bc.batteryName}."
        fi
      fi

      # 2. Fall back to Dell SMBIOS control (/dev/wmi/dell-smbios) without touching CPU/GPU clocks.
      # Note: Some Dell G15 5515 BIOS builds stub tokens 0x0341..0x034A (loc=0xffff, readback=0),
      # returning exit 0 as a no-op; verify readback explicitly before claiming applied=1.
      if [ "$applied" -eq 0 ] && [ -e /dev/wmi/dell-smbios ] && [ -x "${smbiosCtl}" ]; then
        if "${smbiosCtl}" --set-charging-mode="${bc.mode}" >/dev/null 2>&1; then
          if [ "${bc.mode}" = "custom" ]; then
            if "${smbiosCtl}" --set-custom-charge-interval "${toString bc.startPercent}" "${toString bc.endPercent}" >/dev/null 2>&1; then
              tok_loc="$(cat /sys/devices/platform/dell-smbios.0/tokens/0343_location 2>/dev/null || echo "")"
              if [ "$tok_loc" = "0000ffff" ] || [ "$tok_loc" = "ffff" ]; then
                echo "WARNING: nomos-battery-care: Dell SMBIOS token 0x0343 is stubbed (loc=$tok_loc); BIOS blocks OS-level writes (set cap in Dell BIOS F2 -> Power -> Primary Battery Charge Configuration)." >&2
              else
                applied=1
                echo "nomos-battery-care: applied Dell SMBIOS custom ${toString bc.startPercent}%-${toString bc.endPercent}% (zero throttle)."
              fi
            else
              echo "WARNING: nomos-battery-care: smbios-battery-ctl failed setting custom interval ${toString bc.startPercent}%-${toString bc.endPercent}% (BIOS lock?)." >&2
            fi
          else
            tok_loc="$(cat /sys/devices/platform/dell-smbios.0/tokens/0341_location 2>/dev/null || echo "")"
            if [ "$tok_loc" = "0000ffff" ] || [ "$tok_loc" = "ffff" ]; then
              echo "WARNING: nomos-battery-care: Dell SMBIOS token 0x0341 is stubbed (loc=$tok_loc); BIOS blocks OS-level writes (set cap in Dell BIOS F2 -> Power -> Primary Battery Charge Configuration)." >&2
            else
              applied=1
              echo "nomos-battery-care: applied Dell SMBIOS mode ${bc.mode} (zero throttle)."
            fi
          fi
        else
          echo "WARNING: nomos-battery-care: smbios-battery-ctl rejected --set-charging-mode=${bc.mode}; verify Dell BIOS F2 Power settings." >&2
        fi
      fi

      # 3. Always emit health telemetry and journal warnings without failing boot.
      status="$(cat "$bat_dir/status" 2>/dev/null || echo unknown)"
      cap="$(cat "$bat_dir/capacity" 2>/dev/null || echo 0)"
      volt_uv="$(cat "$bat_dir/voltage_now" 2>/dev/null || echo 0)"
      full="$(cat "$bat_dir/charge_full" 2>/dev/null || echo 0)"
      design="$(cat "$bat_dir/charge_full_design" 2>/dev/null || echo 0)"
      soh=0
      if [ "$design" -gt 0 ] 2>/dev/null; then
        soh=$(( full * 100 / design ))
      fi
      echo "nomos-battery-care: ${bc.batteryName} status=$status capacity=''${cap}% voltage_uv=$volt_uv soh=''${soh}% applied=$applied"
      if [ "$soh" -gt 0 ] && [ "$soh" -lt "${toString bc.warnSohPercent}" ]; then
        echo "WARNING: nomos-battery-care: ${bc.batteryName} SoH ''${soh}% < ${toString bc.warnSohPercent}% threshold (pouch swelling risk)." >&2
      fi
      if [ "$cap" -ge 100 ] 2>/dev/null && [ "$volt_uv" -gt 12100000 ] 2>/dev/null; then
        echo "WARNING: nomos-battery-care: ${bc.batteryName} sitting at 100% (''${volt_uv} uV); confirm Dell BIOS charge cap is active if float persists after a brief discharge cycle." >&2
      fi
    '';

  batteryStatusBin =
    let
      bc = cfg.batteryCare;
      batDir = "/sys/class/power_supply/${bc.batteryName}";
    in
    pkgs.writeShellScriptBin "nomos-battery-status" ''
      set -euo pipefail
      bat_dir="${batDir}"
      status="$(cat "$bat_dir/status" 2>/dev/null || echo unknown)"
      cap="$(cat "$bat_dir/capacity" 2>/dev/null || echo 0)"
      volt_uv="$(cat "$bat_dir/voltage_now" 2>/dev/null || echo 0)"
      full="$(cat "$bat_dir/charge_full" 2>/dev/null || echo 0)"
      design="$(cat "$bat_dir/charge_full_design" 2>/dev/null || echo 0)"
      cycles="$(cat "$bat_dir/cycle_count" 2>/dev/null || echo 0)"
      soh=0
      if [ "$design" -gt 0 ] 2>/dev/null; then
        soh=$(( full * 100 / design ))
      fi
      printf 'battery=%s status=%s capacity=%s%% voltage_uv=%s soh=%s%% cycle_count=%s target=%s:%s-%s%%\n' \
        "${bc.batteryName}" "$status" "$cap" "$volt_uv" "$soh" "$cycles" \
        "${bc.mode}" "${toString bc.startPercent}" "${toString bc.endPercent}"
    '';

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

    batteryCare = {
      enable = lib.mkEnableOption "Zero-throttle Li-ion battery charge-limit maintenance and SoH health logging";

      mode = lib.mkOption {
        type = lib.types.enum [ "custom" "primarily_ac" ];
        default = "custom";
        description = "Dell SMBIOS or native sysfs charging mode. Never alters CPU/GPU clocks, TDP, or thermal profiles.";
      };

      startPercent = lib.mkOption {
        type = lib.types.ints.between 50 95;
        default = 50;
        description = "Custom charge start threshold in percent (50..95).";
      };

      endPercent = lib.mkOption {
        type = lib.types.ints.between 55 100;
        default = 80;
        description = "Custom charge stop threshold in percent (55..100, >= startPercent + 5).";
      };

      warnSohPercent = lib.mkOption {
        type = lib.types.ints.between 40 95;
        default = 70;
        description = "Journal warning threshold for battery State of Health (charge_full / charge_full_design).";
      };

      batteryName = lib.mkOption {
        type = lib.types.str;
        default = "BAT1";
        description = "Linux power_supply battery node name (for example BAT0 or BAT1).";
      };

      libsmbiosPackage = lib.mkOption {
        type = lib.types.package;
        default = pkgs.libsmbios;
        description = "Package supplying smbios-battery-ctl for Dell SMBIOS fallback when native 6.12+ sysfs thresholds are absent.";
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
      {
        assertion = !cfg.batteryCare.enable || cfg.batteryCare.endPercent >= cfg.batteryCare.startPercent + 5;
        message = "services.nomos.siliconGovernor.batteryCare.endPercent must be >= startPercent + 5.";
      }
    ];

    environment.systemPackages = lib.optionals cfg.batteryCare.enable [
      cfg.batteryCare.libsmbiosPackage
      batteryStatusBin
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

    systemd.services.nomos-battery-care = lib.mkIf cfg.batteryCare.enable {
      description = "Nomos Zero-Throttle Battery Charge-Limit Maintenance";
      wantedBy = [ "multi-user.target" ];
      after = [
        "systemd-modules-load.service"
        "systemd-udevd.service"
      ];
      serviceConfig = {
        Type = "oneshot";
        RemainAfterExit = true;
        Slice = "nomos-silicon-governor.slice";
        ExecStart = batteryCareScript;
      };
    };
  };
}
