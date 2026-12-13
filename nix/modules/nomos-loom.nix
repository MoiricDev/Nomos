{ config, lib, ... }:

let
  cfg = config.services.nomos.loom;
  stateRoot = "/var/lib/${cfg.stateDirectory}";
  execArgs = [
    (lib.getExe' cfg.package "nomos-loom")
    "serve"
    "--listen"
    cfg.listenAddress
    "--quic-listen"
    cfg.quicListenAddress
    "--db-path"
    "${stateRoot}/loom-leases.sqlite"
    "--vault-dir"
    "${stateRoot}/vault"
    "--state-dir"
    "${stateRoot}/state"
    "--max-leases"
    (toString cfg.maxActiveLeases)
  ]
  ++ lib.optionals (cfg.nodeName != null) [
    "--node-name"
    cfg.nodeName
  ]
  ++ lib.concatMap (pin: [ "--allowed-client-pin" pin ]) cfg.allowedClientPins
  ++ lib.concatMap (pin: [ "--authority-pin" pin ]) cfg.authorityClientPins
  ++ lib.concatMap (pin: [ "--cell-pin" pin ]) cfg.cellClientPins
  ++ lib.optional cfg.behindTlsProxy "--behind-tls-proxy";
in
{
  options.services.nomos.loom = {
    enable = lib.mkEnableOption "Nomos Loom headless pure-IPv6 coordinator service";

    package = lib.mkOption {
      type = lib.types.package;
      description = "Package providing the nomos-loom binary.";
    };

    listenAddress = lib.mkOption {
      type = lib.types.str;
      default = "[::1]:7440";
      description = "Pure-IPv6 HTTP API listen address in [addr]:port format.";
    };

    quicListenAddress = lib.mkOption {
      type = lib.types.str;
      default = "[::1]:7443";
      description = "Pure-IPv6 QUIC RPC listen address in [addr]:port format.";
    };

    stateDirectory = lib.mkOption {
      type = lib.types.str;
      default = "nomos-loom";
      description = "Systemd StateDirectory name under /var/lib for Loom SQLite leases, vault, and state.";
    };

    nodeName = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = null;
      description = "Optional logical coordinator node name reported in telemetry and QUIC heartbeats.";
    };

    maxActiveLeases = lib.mkOption {
      type = lib.types.ints.positive;
      default = 64;
      description = "Maximum number of active credential and workload leases permitted simultaneously.";
    };

    allowedClientPins = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [ ];
      description = "Mandatory mTLS client SPKI SHA-256 hex pins allowed to connect over QUIC.";
    };

    authorityClientPins = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [ ];
      description = "Authority peer SPKI SHA-256 hex pins authorized for plan submission.";
    };

    cellClientPins = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [ ];
      description = "Cell peer SPKI SHA-256 pins authorized for status, telemetry, and receipts.";
    };

    behindTlsProxy = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = "Acknowledge that non-loopback HTTP binds sit behind a TLS-terminating proxy.";
    };

    credentials = lib.mkOption {
      type = lib.types.attrsOf lib.types.str;
      default = { };
      example = {
        "vault.key" = "/etc/nomos/secrets/vault.key";
      };
      description = "Key material staged into the service via systemd LoadCredential (never copied into the Nix store).";
    };
  };

  config = lib.mkIf cfg.enable {
    assertions = [
      {
        assertion = lib.hasPrefix "[" cfg.listenAddress && lib.hasInfix "]:" cfg.listenAddress;
        message = "services.nomos.loom.listenAddress must be an IPv6 [addr]:port address.";
      }
      {
        assertion = lib.hasPrefix "[" cfg.quicListenAddress && lib.hasInfix "]:" cfg.quicListenAddress;
        message = "services.nomos.loom.quicListenAddress must be an IPv6 [addr]:port address.";
      }
    ];

    systemd.services.nomos-loom = {
      description = "Nomos Loom Headless IPv6 Coordinator";
      after = [ "network-online.target" ];
      wants = [ "network-online.target" ];
      wantedBy = [ "multi-user.target" ];
      serviceConfig = {
        Type = "simple";
        DynamicUser = true;
        StateDirectory = cfg.stateDirectory;
        StateDirectoryMode = "0700";
        LoadCredential = lib.mapAttrsToList (name: path: "${name}:${toString path}") cfg.credentials;
        ExecStart = lib.escapeShellArgs execArgs;
        Restart = "on-failure";
        RestartSec = "5s";
        UMask = "0077";
        NoNewPrivileges = true;
        PrivateTmp = true;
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
        RestrictAddressFamilies = [ "AF_INET6" "AF_UNIX" ];
        SystemCallArchitectures = "native";
        CapabilityBoundingSet = "";
        AmbientCapabilities = "";
      };
    };
  };
}
