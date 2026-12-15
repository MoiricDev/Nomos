{ config, lib, ... }:

let
  cfg = config.services.nomos.sovereignSeam;

  isValidRuntimeSocketPath =
    path:
    lib.hasPrefix "/" path
    && builtins.stringLength path >= 2
    && path != "/tmp"
    && !(lib.hasPrefix "/tmp/" path)
    && path != "/dev/shm"
    && !(lib.hasPrefix "/dev/shm/" path);

  devIngressAddr =
    if cfg.acumen.devIngress.address == "::1" then
      "[::1]:${toString cfg.acumen.devIngress.port}"
    else
      "${cfg.acumen.devIngress.address}:${toString cfg.acumen.devIngress.port}";
in
{
  options.services.nomos.sovereignSeam = {
    enable = lib.mkEnableOption "Nomos Sovereign Service and Observability Seam (Spindle, Acumen, HexCore)";

    spindle = {
      package = lib.mkOption {
        type = lib.types.nullOr lib.types.package;
        default = null;
        description = "Optional package providing the nomos-spindle daemon.";
      };

      socketPath = lib.mkOption {
        type = lib.types.str;
        default = "/run/spindle/spindle.sock";
        description = "Absolute Unix domain socket path for nomos-spindle (must not be under /tmp or /dev/shm).";
      };

      stateDir = lib.mkOption {
        type = lib.types.str;
        default = "/var/lib/fabrico11y";
        description = "Persistent state directory for FabricO11y Spindle telemetry.";
      };
    };

    acumen = {
      package = lib.mkOption {
        type = lib.types.nullOr lib.types.package;
        default = null;
        description = "Optional package providing the nomos-acumen inference runtime.";
      };

      socketPath = lib.mkOption {
        type = lib.types.str;
        default = "/run/acumen/acumen.sock";
        description = "Absolute Unix domain socket path for nomos-acumen (must not be under /tmp or /dev/shm).";
      };

      devIngress = {
        enable = lib.mkOption {
          type = lib.types.bool;
          default = false;
          description = "Enable opt-in loopback-only HTTP development ingress for nomos-acumen.";
        };

        address = lib.mkOption {
          type = lib.types.str;
          default = "127.0.0.1";
          description = "Loopback bind address for devIngress (only 127.0.0.1 or ::1 allowed).";
        };

        port = lib.mkOption {
          type = lib.types.port;
          default = 8080;
          description = "Loopback TCP port for nomos-acumen devIngress.";
        };
      };
    };

    hexcore = {
      package = lib.mkOption {
        type = lib.types.nullOr lib.types.package;
        default = null;
        description = "Optional package providing the nomos-hexcore control-plane agent.";
      };
    };
  };

  config = lib.mkIf cfg.enable {
    assertions = [
      {
        assertion = isValidRuntimeSocketPath cfg.spindle.socketPath;
        message = "services.nomos.sovereignSeam.spindle.socketPath (${cfg.spindle.socketPath}) must be an absolute path not equal to or under /tmp or /dev/shm.";
      }
      {
        assertion = isValidRuntimeSocketPath cfg.acumen.socketPath;
        message = "services.nomos.sovereignSeam.acumen.socketPath (${cfg.acumen.socketPath}) must be an absolute path not equal to or under /tmp or /dev/shm.";
      }
      {
        assertion =
          !cfg.acumen.devIngress.enable
          || builtins.elem cfg.acumen.devIngress.address [ "127.0.0.1" "::1" ];
        message = "services.nomos.sovereignSeam.acumen.devIngress.address (${cfg.acumen.devIngress.address}) must be loopback (127.0.0.1 or ::1).";
      }
    ];

    systemd.slices.fabrico11y = {
      description = "FabricO11y Sovereign Observability Slice";
      sliceConfig = {
        CPUAccounting = true;
        MemoryAccounting = true;
        IOAccounting = true;
        TasksAccounting = true;
        MemoryHigh = "256M";
        MemoryMax = "512M";
        CPUQuota = "15%";
        IOWeight = 30;
        TasksMax = 64;
      };
    };

    systemd.tmpfiles.rules = [
      "d ${cfg.spindle.stateDir} 0750 root root -"
    ];

    systemd.services.nomos-spindle = lib.mkIf (cfg.spindle.package != null) {
      description = "Nomos Sovereign Spindle Telemetry Daemon";
      wantedBy = [ "multi-user.target" ];
      after = [ "local-fs.target" ];
      serviceConfig = {
        Slice = "fabrico11y.slice";
        StateDirectory = "fabrico11y";
        StateDirectoryMode = "0750";
        RuntimeDirectory = "spindle";
        RuntimeDirectoryMode = "0750";
        ExecStart = "${lib.getExe cfg.spindle.package} --socket ${lib.escapeShellArg cfg.spindle.socketPath} --state-dir ${lib.escapeShellArg cfg.spindle.stateDir}";
        Restart = "on-failure";
      };
    };

    systemd.services.nomos-acumen = lib.mkIf (cfg.acumen.package != null) {
      description = "Nomos Sovereign Acumen Inference Runtime";
      wantedBy = [ "multi-user.target" ];
      after = [ "nomos-spindle.service" ];
      environment = {
        ACUMEN_SOCKET = cfg.acumen.socketPath;
        SPINDLE_SOCKET = cfg.spindle.socketPath;
      } // lib.optionalAttrs cfg.acumen.devIngress.enable {
        ACUMEN_DEV_INGRESS = devIngressAddr;
      };
      serviceConfig = {
        LimitMEMLOCK = "infinity";
        RuntimeDirectory = "acumen";
        RuntimeDirectoryMode = "0750";
        ExecStart =
          "${lib.getExe cfg.acumen.package} --socket ${lib.escapeShellArg cfg.acumen.socketPath} --spindle-socket ${lib.escapeShellArg cfg.spindle.socketPath}"
          + lib.optionalString cfg.acumen.devIngress.enable " --dev-ingress ${lib.escapeShellArg devIngressAddr}";
        Restart = "on-failure";
      };
    };

    systemd.services.nomos-hexcore = lib.mkIf (cfg.hexcore.package != null) {
      description = "Nomos Sovereign HexCore Control Agent";
      wantedBy = [ "multi-user.target" ];
      after = [ "nomos-spindle.service" "nomos-acumen.service" ];
      requires = [ "nomos-acumen.service" ];
      environment = {
        ACUMEN_SOCKET = cfg.acumen.socketPath;
        SPINDLE_SOCKET = cfg.spindle.socketPath;
      };
      serviceConfig = {
        ExecStart = lib.getExe cfg.hexcore.package;
        Restart = "on-failure";
      };
    };
  };
}
