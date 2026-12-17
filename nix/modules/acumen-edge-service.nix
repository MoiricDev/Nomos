{ config, lib, pkgs, ... }:

let
  cfg = config.services.nomos.acumenEdge;

  parseIpv4Octets =
    addr:
    let
      parts = builtins.match "^([0-9]+)\\.([0-9]+)\\.([0-9]+)\\.([0-9]+)$" addr;
      isCanonicalOctet =
        s:
        (s == "0" || builtins.match "^[1-9][0-9]*$" s != null)
        && builtins.stringLength s <= 3
        && lib.toInt s <= 255;
    in
    if parts != null && builtins.all isCanonicalOctet parts then
      map lib.toInt parts
    else
      null;

  v4 = parseIpv4Octets cfg.bindAddress;

  isValidIpv6Ula =
    addr:
    addr != "::"
    && builtins.match "^[fF][cCdD][0-9a-fA-F]{2}:[0-9a-fA-F:]+$" addr != null
    && builtins.match ".*:::.*" addr == null
    && builtins.match ".*::.*::.*" addr == null
    && builtins.match ".*[^:]:$" addr == null;

  isLoopbackBind =
    cfg.bindAddress == "::1"
    || (v4 != null && builtins.elemAt v4 0 == 127);

  isPrivateMeshBind =
    isValidIpv6Ula cfg.bindAddress
    || (
      v4 != null
      && (
        (
          builtins.elemAt v4 0 == 100
          && builtins.elemAt v4 1 >= 64
          && builtins.elemAt v4 1 <= 127
        )
        || (
          builtins.elemAt v4 0 == 10
          && builtins.elemAt v4 1 == 77
          && builtins.elemAt v4 2 == 0
        )
      )
    );

  isIpv6Bind = lib.hasInfix ":" cfg.bindAddress;

  bindEndpoint =
    if isIpv6Bind then
      "[${cfg.bindAddress}]:${toString cfg.port}"
    else
      "${cfg.bindAddress}:${toString cfg.port}";

  isSafeCredentialPath =
    path:
    lib.hasPrefix "/" path
    && builtins.stringLength path >= 2
    && path != "/tmp"
    && !(lib.hasPrefix "/tmp/" path)
    && path != "/dev/shm"
    && !(lib.hasPrefix "/dev/shm/" path);

  hasForbiddenSecretArg =
    arg:
    lib.hasPrefix "--bearer-token=" arg
    || arg == "--bearer-token"
    || lib.hasPrefix "--token=" arg
    || arg == "--token"
    || lib.hasPrefix "--api-key=" arg
    || arg == "--api-key";

  stopPostResetScript = pkgs.writeShellScript "nomos-acumen-edge-stop-post" ''
    set -euo pipefail
    if [ -x ${lib.escapeShellArg cfg.nvidiaSmiPath} ]; then
      ${lib.escapeShellArg cfg.nvidiaSmiPath} -rgc || true
    fi
    for epp_path in /sys/devices/system/cpu/cpufreq/policy*/energy_performance_preference; do
      if [ -w "$epp_path" ]; then
        printf '%s\n' ${lib.escapeShellArg cfg.resetEppValue} > "$epp_path" || true
      fi
    done
  '';

  escapedExtraArgs = map lib.escapeShellArg cfg.extraArgs;
in
{
  options.services.nomos.acumenEdge = {
    enable = lib.mkEnableOption "Nomos authenticated private-mesh Acumen edge inference service with idle park (ADR 0043)";

    package = lib.mkOption {
      type = lib.types.nullOr lib.types.package;
      default = null;
      description = "Optional package providing the Acumen edge serving binary.";
    };

    bindAddress = lib.mkOption {
      type = lib.types.str;
      default = "127.0.0.1";
      description = ''
        Listener IPv4 or IPv6 bind address. Must be loopback (127.0.0.0/8 or ::1)
        or an approved private encrypted mesh address (100.64.0.0/10, fc00::/7, or
        10.77.0.0/24). Wildcard (0.0.0.0, ::) and unapproved LAN or public addresses
        fail NixOS evaluation.
      '';
    };

    port = lib.mkOption {
      type = lib.types.port;
      default = 8080;
      description = "TCP listener port for the Acumen edge serving endpoint.";
    };

    bearerTokenFile = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = null;
      description = ''
        Absolute host path to a 0400/0600 bearer-token credential file injected via
        systemd LoadCredential=acumen_bearer_token:<path>. Required whenever
        bindAddress targets a private encrypted mesh address, and forbidden under
        /tmp or /dev/shm.
      '';
    };

    idleUnloadSecs = lib.mkOption {
      type = lib.types.ints.between 30 3600;
      default = 300;
      description = "Idle model-unload timeout in seconds (30..=3600) forwarded via --idle-unload-secs.";
    };

    nvidiaSmiPath = lib.mkOption {
      type = lib.types.str;
      default = "/run/current-system/sw/bin/nvidia-smi";
      description = "Executable path to nvidia-smi invoked with -rgc in ExecStopPost.";
    };

    resetEppValue = lib.mkOption {
      type = lib.types.enum [ "balance_performance" "balance_power" "power" ];
      default = "balance_performance";
      description = "AMD P-State energy_performance_preference value restored in ExecStopPost.";
    };

    extraArgs = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [ ];
      description = "Additional non-secret CLI arguments forwarded to ExecStart.";
    };
  };

  config = lib.mkIf cfg.enable {
    assertions = [
      {
        assertion = isLoopbackBind || isPrivateMeshBind;
        message = "services.nomos.acumenEdge.bindAddress (${cfg.bindAddress}) must be loopback (127.0.0.0/8, ::1) or private encrypted mesh (100.64.0.0/10, fc00::/7, 10.77.0.0/24); wildcard and unapproved LAN/public binds are forbidden (ADR 0043).";
      }
      {
        assertion = !isPrivateMeshBind || (cfg.bearerTokenFile != null);
        message = "services.nomos.acumenEdge.bearerTokenFile is required when bindAddress (${cfg.bindAddress}) targets a private encrypted mesh (ADR 0043).";
      }
      {
        assertion = cfg.bearerTokenFile == null || isSafeCredentialPath cfg.bearerTokenFile;
        message = "services.nomos.acumenEdge.bearerTokenFile must be an absolute path outside /tmp and /dev/shm (ADR 0043).";
      }
      {
        assertion = !(builtins.any hasForbiddenSecretArg cfg.extraArgs);
        message = "services.nomos.acumenEdge.extraArgs must not carry bearer secrets on CLI argv; inject secrets via bearerTokenFile and systemd LoadCredential (ADR 0043).";
      }
    ];

    systemd.slices.nomos-acumen-edge = {
      description = "Nomos Authenticated Private-Mesh Acumen Edge Service Slice";
      sliceConfig = {
        CPUAccounting = true;
        MemoryAccounting = true;
        IOAccounting = true;
        TasksAccounting = true;
      };
    };

    systemd.services.nomos-acumen-edge = lib.mkIf (cfg.package != null) {
      description = "Nomos Authenticated Private-Mesh Acumen Edge Inference Service";
      wantedBy = [ "multi-user.target" ];
      after = [ "network-online.target" ];
      wants = [ "network-online.target" ];
      environment = {
        CUDA_MODULE_LOADING = "LAZY";
        MALLOC_ARENA_MAX = "1";
      };
      serviceConfig = {
        Type = "simple";
        Slice = "nomos-acumen-edge.slice";
        RuntimeDirectory = "acumen-edge";
        RuntimeDirectoryMode = "0750";
        LimitMEMLOCK = "infinity";
        LoadCredential = lib.optional (cfg.bearerTokenFile != null) "acumen_bearer_token:${cfg.bearerTokenFile}";
        ExecStart = lib.concatStringsSep " " (
          [
            (lib.getExe cfg.package)
            "serve"
            "http"
            "--bind"
            (lib.escapeShellArg bindEndpoint)
            "--idle-unload-secs"
            (toString cfg.idleUnloadSecs)
          ]
          ++ lib.optionals (cfg.bearerTokenFile != null) [
            "--bearer-token-credential"
            "acumen_bearer_token"
          ]
          ++ escapedExtraArgs
        );
        ExecStopPost = "+${stopPostResetScript}";
        Restart = "on-failure";
      };
    };
  };
}
