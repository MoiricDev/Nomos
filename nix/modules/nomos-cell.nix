{ config, lib, ... }:

let
  cfg = config.services.nomos.cell;
  canonArg = toString cfg.canonPath;
  bundleArgs = lib.optionals (cfg.bundlePath != null) [
    "--bundle"
    (toString cfg.bundlePath)
  ];
  execArgs = [
    (lib.getExe' cfg.package "nomos-cell")
    "--state"
    "/var/lib/${cfg.stateDirectory}"
    "enforce"
    "--canon"
    canonArg
  ] ++ bundleArgs;
in
{
  options.services.nomos.cell = {
    enable = lib.mkEnableOption "Nomos Cell node-resident state convergence service and timer";

    package = lib.mkOption {
      type = lib.types.package;
      description = "Package providing the nomos-cell binary.";
    };

    canonPath = lib.mkOption {
      type = lib.types.path;
      default = "/etc/nomos/canon.cbor";
      description = "Runtime path to the compiled Canon artifact enforced by nomos-cell.";
    };

    bundlePath = lib.mkOption {
      type = lib.types.nullOr lib.types.path;
      default = null;
      description = "Optional runtime path to the artifact bundle directory passed to nomos-cell enforce.";
    };

    stateDirectory = lib.mkOption {
      type = lib.types.str;
      default = "nomos";
      description = "Systemd StateDirectory name under /var/lib for nomos-cell local state and event spool.";
    };

    onBootSec = lib.mkOption {
      type = lib.types.str;
      default = "2min";
      description = "Delay after boot before the first nomos-cell convergence run.";
    };

    onUnitActiveSec = lib.mkOption {
      type = lib.types.str;
      default = "15min";
      description = "Interval between periodic nomos-cell convergence runs.";
    };

    mode = lib.mkOption {
      type = lib.types.enum [ "unprivileged" "system-switch" ];
      default = "unprivileged";
      description = "Execution mode: unprivileged uses DynamicUser and ProtectSystem=strict; system-switch permits system generation activation.";
    };
  };

  config = lib.mkIf cfg.enable {
    systemd.services.nomos-cell = {
      description = "Nomos Cell State Convergence";
      after = [ "network-online.target" ];
      wants = [ "network-online.target" ];
      unitConfig = {
        ConditionPathExists = canonArg;
      };
      serviceConfig = {
        Type = "oneshot";
        StateDirectory = cfg.stateDirectory;
        StateDirectoryMode = "0700";
        ExecStart = lib.escapeShellArgs execArgs;
        ReadOnlyPaths = [ canonArg ] ++ lib.optional (cfg.bundlePath != null) (toString cfg.bundlePath);
        UMask = "0077";
        PrivateTmp = true;
        SystemCallArchitectures = "native";
      } // lib.optionalAttrs (cfg.mode == "unprivileged") {
        DynamicUser = true;
        NoNewPrivileges = true;
        ProtectSystem = "strict";
        ProtectHome = true;
        ProtectKernelTunables = true;
        ProtectKernelModules = true;
        ProtectControlGroups = true;
        ProtectClock = true;
        ProtectHostname = true;
        LockPersonality = true;
        MemoryDenyWriteExecute = true;
        RestrictRealtime = true;
        RestrictSUIDSGID = true;
        RestrictNamespaces = true;
        CapabilityBoundingSet = "";
        AmbientCapabilities = "";
      };
    };

    systemd.timers.nomos-cell = {
      description = "Periodic Nomos Cell Convergence Timer";
      wantedBy = [ "timers.target" ];
      timerConfig = {
        OnBootSec = cfg.onBootSec;
        OnUnitActiveSec = cfg.onUnitActiveSec;
        RandomizedDelaySec = "30s";
        Unit = "nomos-cell.service";
      };
    };
  };
}
