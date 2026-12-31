{ config, lib, pkgs, ... }:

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

  milieuBindAddr =
    if cfg.milieu.bindAddress == "::1" then
      "[::1]:${toString cfg.milieu.port}"
    else
      "${cfg.milieu.bindAddress}:${toString cfg.milieu.port}";

  isTailscaleDomain =
    s:
    let
      lower = lib.toLower s;
    in
    lib.hasSuffix ".ts.net" lower
    || lib.hasInfix ".ts.net:" lower
    || lib.hasInfix ".ts.net/" lower;

  isValidHostEntry =
    h:
    h != ""
    && builtins.match "^[[:print:]]+$" h != null
    && !(lib.hasInfix "\n" h)
    && !(lib.hasInfix "\r" h)
    && !(isTailscaleDomain h);

  isValidPublicOrigin =
    o:
    (lib.hasPrefix "https://" o || lib.hasPrefix "http://" o)
    && builtins.match "^[[:print:]]+$" o != null
    && !(lib.hasInfix "\n" o)
    && !(lib.hasInfix "\r" o)
    && !(isTailscaleDomain o);

  spindleConfigFile = pkgs.writeText "spindle.toml" ''
    version = 1
    socket = ${builtins.toJSON cfg.spindle.socketPath}
    storage = ${builtins.toJSON cfg.spindle.stateDir}
    quota_bytes = ${toString cfg.spindle.quotaBytes}
  '';

  acumenExtraArgs = map lib.escapeShellArg cfg.acumen.extraArgs;
  hexcoreExtraArgs = map lib.escapeShellArg cfg.hexcore.extraArgs;
  milieuHostArgs = lib.concatMap (h: [ "--allow-host" (lib.escapeShellArg h) ]) cfg.milieu.allowHosts;
in
{
  options.services.nomos.sovereignSeam = {
    enable = lib.mkEnableOption "Nomos Sovereign Service and Observability Seam (Spindle, Acumen, HexCore, Milieu)";

    spindle = {
      package = lib.mkOption {
        type = lib.types.nullOr lib.types.package;
        default = null;
        description = "Optional package providing the FabricO11y spindle daemon.";
      };

      socketPath = lib.mkOption {
        type = lib.types.str;
        default = "/run/spindle/spindle.sock";
        description = "Absolute Unix domain socket path for spindle (must not be under /tmp or /dev/shm).";
      };

      stateDir = lib.mkOption {
        type = lib.types.str;
        default = "/var/lib/fabrico11y";
        description = "Persistent state directory for FabricO11y Spindle telemetry.";
      };

      quotaBytes = lib.mkOption {
        type = lib.types.ints.positive;
        default = 268435456;
        description = "Durable custody storage quota in bytes written to spindle.toml.";
      };
    };

    acumen = {
      package = lib.mkOption {
        type = lib.types.nullOr lib.types.package;
        default = null;
        description = "Optional package providing the acumen-cli sovereign inference runtime.";
      };

      socketPath = lib.mkOption {
        type = lib.types.str;
        default = "/run/acumen/acumen.sock";
        description = "Absolute Unix domain socket path for acumen-cli serve-uds (must not be under /tmp or /dev/shm).";
      };

      backend = lib.mkOption {
        type = lib.types.enum [ "8b" "24b" "fake" ];
        default = "8b";
        description = "Backend selected via acumen-cli --backend (8b, 24b, or fake).";
      };

      extraArgs = lib.mkOption {
        type = lib.types.listOf lib.types.str;
        default = [ ];
        description = "Additional CLI arguments forwarded to acumen-cli (for example --q4, --gguf, or --skew).";
      };

      devIngress = {
        enable = lib.mkOption {
          type = lib.types.bool;
          default = false;
          description = "Enable opt-in loopback-only HTTP development ingress (acumen-cli dev-serve).";
        };

        address = lib.mkOption {
          type = lib.types.str;
          default = "127.0.0.1";
          description = "Loopback bind address for devIngress (only 127.0.0.1 or ::1 allowed).";
        };

        port = lib.mkOption {
          type = lib.types.port;
          default = 8080;
          description = "Loopback TCP port for acumen-cli dev-serve.";
        };
      };
    };

    hexcore = {
      package = lib.mkOption {
        type = lib.types.nullOr lib.types.package;
        default = null;
        description = "Optional package providing the HexCore UDS control-plane daemon.";
      };

      socketPath = lib.mkOption {
        type = lib.types.str;
        default = "/run/hexcore/daemon.sock";
        description = "Absolute Unix domain socket path for hexcore daemon (must not be under /tmp or /dev/shm).";
      };

      extraArgs = lib.mkOption {
        type = lib.types.listOf lib.types.str;
        default = [ ];
        description = "Additional session flags forwarded to hexcore daemon.";
      };
    };

    milieu = {
      package = lib.mkOption {
        type = lib.types.nullOr lib.types.package;
        default = null;
        description = "Optional package providing the stateless Milieu operator gateway.";
      };

      bindAddress = lib.mkOption {
        type = lib.types.str;
        default = "127.0.0.1";
        description = "Loopback-only HTTP/SSE listener address for milieu gateway (127.0.0.1 or ::1).";
      };

      port = lib.mkOption {
        type = lib.types.port;
        default = 7420;
        description = "Loopback TCP port for milieu gateway behind a wg-nomos or TLS ingress proxy.";
      };

      controlSocketPath = lib.mkOption {
        type = lib.types.str;
        default = "/run/milieu/gateway.sock";
        description = "Absolute private control Unix domain socket path for milieu pair/devices (outside /tmp and /dev/shm).";
      };

      allowHosts = lib.mkOption {
        type = lib.types.listOf lib.types.str;
        default = [ ];
        description = "Additional Host allowlist entries for wg-nomos (.nomos.internal, .mesh.mosoti.dev) or .stage.mosoti.dev proxies (.ts.net forbidden).";
      };

      publicOrigin = lib.mkOption {
        type = lib.types.nullOr lib.types.str;
        default = null;
        description = "Optional external HTTPS/HTTP public origin fronted over wg-nomos or Caddy TLS (.ts.net forbidden).";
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
        assertion = isValidRuntimeSocketPath cfg.hexcore.socketPath;
        message = "services.nomos.sovereignSeam.hexcore.socketPath (${cfg.hexcore.socketPath}) must be an absolute path not equal to or under /tmp or /dev/shm.";
      }
      {
        assertion = isValidRuntimeSocketPath cfg.milieu.controlSocketPath;
        message = "services.nomos.sovereignSeam.milieu.controlSocketPath (${cfg.milieu.controlSocketPath}) must be an absolute path not equal to or under /tmp or /dev/shm.";
      }
      {
        assertion =
          !cfg.acumen.devIngress.enable
          || builtins.elem cfg.acumen.devIngress.address [ "127.0.0.1" "::1" ];
        message = "services.nomos.sovereignSeam.acumen.devIngress.address (${cfg.acumen.devIngress.address}) must be loopback (127.0.0.1 or ::1).";
      }
      {
        assertion = builtins.elem cfg.milieu.bindAddress [ "127.0.0.1" "::1" ];
        message = "services.nomos.sovereignSeam.milieu.bindAddress (${cfg.milieu.bindAddress}) must be loopback (127.0.0.1 or ::1) (ADR 0045).";
      }
      {
        assertion = builtins.all isValidHostEntry cfg.milieu.allowHosts;
        message = "services.nomos.sovereignSeam.milieu.allowHosts entries must be non-empty printable hostnames and must not target retired .ts.net domains (ADR 0045).";
      }
      {
        assertion = cfg.milieu.publicOrigin == null || isValidPublicOrigin cfg.milieu.publicOrigin;
        message = "services.nomos.sovereignSeam.milieu.publicOrigin must be a printable http:// or https:// origin and must not target retired .ts.net domains (ADR 0045).";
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
        Type = "notify";
        Slice = "fabrico11y.slice";
        StateDirectory = "fabrico11y";
        StateDirectoryMode = "0750";
        RuntimeDirectory = "spindle";
        RuntimeDirectoryMode = "0750";
        ExecStart = "${lib.getExe cfg.spindle.package} serve ${spindleConfigFile}";
        Restart = "on-failure";
      };
    };

    systemd.services.nomos-acumen = lib.mkIf (cfg.acumen.package != null) {
      description = "Nomos Sovereign Acumen Inference Runtime (UDS)";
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
        ExecStart = lib.concatStringsSep " " (
          [
            (lib.getExe cfg.acumen.package)
            "serve-uds"
            "--socket"
            (lib.escapeShellArg cfg.acumen.socketPath)
            "--backend"
            cfg.acumen.backend
          ]
          ++ acumenExtraArgs
        );
        Restart = "on-failure";
      };
    };

    systemd.services.nomos-acumen-dev = lib.mkIf (cfg.acumen.package != null && cfg.acumen.devIngress.enable) {
      description = "Nomos Sovereign Acumen Loopback Development Ingress";
      wantedBy = [ "multi-user.target" ];
      after = [ "nomos-spindle.service" ];
      environment = {
        ACUMEN_DEV_INGRESS = devIngressAddr;
        ACUMEN_SOCKET = cfg.acumen.socketPath;
        SPINDLE_SOCKET = cfg.spindle.socketPath;
      };
      serviceConfig = {
        LimitMEMLOCK = "infinity";
        ExecStart = lib.concatStringsSep " " (
          [
            (lib.getExe cfg.acumen.package)
            "dev-serve"
            "--bind"
            (lib.escapeShellArg devIngressAddr)
            "--backend"
            cfg.acumen.backend
          ]
          ++ acumenExtraArgs
        );
        Restart = "on-failure";
      };
    };

    systemd.services.nomos-hexcore = lib.mkIf (cfg.hexcore.package != null) {
      description = "Nomos Sovereign HexCore Control Daemon (UDS)";
      wantedBy = [ "multi-user.target" ];
      after = [ "nomos-spindle.service" "nomos-acumen.service" ];
      requires = [ "nomos-acumen.service" ];
      environment = {
        ACUMEN_SOCKET = cfg.acumen.socketPath;
        SPINDLE_SOCKET = cfg.spindle.socketPath;
        HEXCORE_DAEMON_SOCKET = cfg.hexcore.socketPath;
      };
      serviceConfig = {
        RuntimeDirectory = "hexcore";
        RuntimeDirectoryMode = "0700";
        ExecStart = lib.concatStringsSep " " (
          [
            (lib.getExe cfg.hexcore.package)
            "daemon"
            "--socket"
            (lib.escapeShellArg cfg.hexcore.socketPath)
          ]
          ++ hexcoreExtraArgs
        );
        Restart = "on-failure";
      };
    };

    systemd.services.nomos-milieu-gateway = lib.mkIf (cfg.milieu.package != null) {
      description = "Nomos Sovereign Milieu Loopback Operator Gateway";
      wantedBy = [ "multi-user.target" ];
      after = [ "nomos-spindle.service" "nomos-hexcore.service" ];
      requires = [ "nomos-hexcore.service" ];
      environment = {
        SPINDLE_SOCKET = cfg.spindle.socketPath;
      } // lib.optionalAttrs (cfg.milieu.publicOrigin != null) {
        MILIEU_GATEWAY_PUBLIC_ORIGIN = cfg.milieu.publicOrigin;
      };
      serviceConfig = {
        Type = "simple";
        NoNewPrivileges = true;
        PrivateTmp = true;
        ProtectSystem = "strict";
        RuntimeDirectory = "milieu";
        RuntimeDirectoryMode = "0700";
        StateDirectory = "milieu";
        StateDirectoryMode = "0700";
        ExecStart = lib.concatStringsSep " " (
          [
            (lib.getExe cfg.milieu.package)
            "gateway"
            "--bind"
            (lib.escapeShellArg milieuBindAddr)
            "--socket"
            (lib.escapeShellArg cfg.hexcore.socketPath)
            "--control-socket"
            (lib.escapeShellArg cfg.milieu.controlSocketPath)
            "--spindle-socket"
            (lib.escapeShellArg cfg.spindle.socketPath)
          ]
          ++ milieuHostArgs
          ++ lib.optionals (cfg.milieu.publicOrigin != null) [
            "--public-origin"
            (lib.escapeShellArg cfg.milieu.publicOrigin)
          ]
        );
        Restart = "on-failure";
      };
    };
  };
}
