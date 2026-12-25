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

  isHexGroup = g: builtins.match "^[0-9a-fA-F]{1,4}$" g != null;

  isValidIpv6Ula =
    addr:
    if
      addr == "::"
      || builtins.match "^[0-9a-fA-F:]+$" addr == null
      || builtins.match ".*:::.*" addr != null
    then
      false
    else
      let
        dcParts = lib.splitString "::" addr;
        numDcParts = builtins.length dcParts;
        splitNonEmpty = s: if s == "" then [ ] else lib.splitString ":" s;
      in
      if numDcParts == 1 then
        let
          groups = lib.splitString ":" addr;
        in
        builtins.length groups == 8
        && builtins.all isHexGroup groups
        && builtins.match "^[fF][cCdD][0-9a-fA-F]{2}$" (builtins.elemAt groups 0) != null
      else if numDcParts == 2 then
        let
          leftRaw = builtins.elemAt dcParts 0;
          rightRaw = builtins.elemAt dcParts 1;
          left = splitNonEmpty leftRaw;
          right = splitNonEmpty rightRaw;
          total = builtins.length left + builtins.length right;
        in
        left != [ ]
        && !(lib.hasPrefix ":" leftRaw)
        && !(lib.hasSuffix ":" leftRaw)
        && !(lib.hasPrefix ":" rightRaw)
        && !(lib.hasSuffix ":" rightRaw)
        && total < 8
        && builtins.all isHexGroup left
        && builtins.all isHexGroup right
        && builtins.match "^[fF][cCdD][0-9a-fA-F]{2}$" (builtins.elemAt left 0) != null
      else
        false;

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

  isCleanAbsolutePath =
    path:
    builtins.match "^/[a-zA-Z0-9/_.-]+$" path != null
    && !(lib.hasSuffix "/" path)
    && !(lib.hasInfix "//" path)
    && (
      let
        segments = lib.drop 1 (lib.splitString "/" path);
      in
      segments != [ ]
      && builtins.all (seg: seg != "" && seg != "." && seg != "..") segments
    );

  isUnderDir =
    dir: path:
    path == dir || lib.hasPrefix "${dir}/" path;

  isSafeCredentialPath =
    path:
    isCleanAbsolutePath path
    && !(isUnderDir builtins.storeDir path)
    && !(isUnderDir "/nix/store" path)
    && !(isUnderDir "/tmp" path)
    && !(isUnderDir "/var/tmp" path)
    && !(isUnderDir "/dev/shm" path);

  forbiddenExtraArgPrefixes = [
    "--auth-token"
    "--bearer-token"
    "--token"
    "--api-key"
    "--secret"
    "--credential"
    "--bind"
    "--port"
    "--idle-unload-secs"
    "--service-mode"
    "--max-ragged-tokens"
    "--vram-cap-mib"
  ];

  hasForbiddenExtraArg =
    arg:
    builtins.match "^[[:print:]]+$" arg == null
    || lib.hasInfix "\n" arg
    || lib.hasInfix "\r" arg
    || builtins.any (prefix: lib.hasPrefix prefix arg) forbiddenExtraArgPrefixes
    || arg == "-b"
    || lib.hasPrefix "-b=" arg
    || arg == "-p"
    || lib.hasPrefix "-p=" arg;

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
        Canonical absolute host path to a 0400/0600 bearer-token credential file
        injected via systemd LoadCredential=acumen_bearer_token:<path>. Required
        whenever bindAddress targets a private encrypted mesh address, and
        forbidden under /nix/store, /tmp, /var/tmp, or /dev/shm.
      '';
    };

    idleUnloadSecs = lib.mkOption {
      type = lib.types.ints.between 30 3600;
      default = 300;
      description = "Idle model-unload timeout in seconds (30..=3600) forwarded via --idle-unload-secs.";
    };

    serviceMode = lib.mkOption {
      type = lib.types.enum [ "turnkey" "ragged-retrieval" ];
      default = "turnkey";
      description = "Acumen edge serving mode (turnkey chat or SplitLoom6G4G ragged-retrieval).";
    };

    maxRaggedTokens = lib.mkOption {
      type = lib.types.nullOr (lib.types.ints.between 512 32768);
      default = null;
      description = "Optional ragged batch token ceiling forwarded via --max-ragged-tokens.";
    };

    vramCapMib = lib.mkOption {
      type = lib.types.nullOr (lib.types.ints.between 1024 24576);
      default = null;
      description = "Optional static VRAM arena cap in MiB forwarded via --vram-cap-mib.";
    };

    nvidiaSmiPath = lib.mkOption {
      type = lib.types.str;
      default = "/run/current-system/sw/bin/nvidia-smi";
      description = "Canonical absolute executable path to nvidia-smi invoked with -rgc in ExecStopPost.";
    };

    resetEppValue = lib.mkOption {
      type = lib.types.enum [ "balance_performance" "balance_power" "power" ];
      default = "balance_performance";
      description = "AMD P-State energy_performance_preference value restored in ExecStopPost.";
    };

    extraArgs = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [ ];
      description = "Additional non-secret, non-override CLI arguments forwarded to ExecStart.";
    };
  };

  config = lib.mkIf cfg.enable {
    assertions = [
      {
        assertion = isLoopbackBind || isPrivateMeshBind;
        message = "services.nomos.acumenEdge.bindAddress (${cfg.bindAddress}) must be loopback (127.0.0.0/8, ::1) or RFC 4291 private encrypted mesh (100.64.0.0/10, fc00::/7, 10.77.0.0/24); wildcard and unapproved LAN/public binds are forbidden (ADR 0043).";
      }
      {
        assertion = !isPrivateMeshBind || (cfg.bearerTokenFile != null);
        message = "services.nomos.acumenEdge.bearerTokenFile is required when bindAddress (${cfg.bindAddress}) targets a private encrypted mesh (ADR 0043).";
      }
      {
        assertion = cfg.bearerTokenFile == null || isSafeCredentialPath cfg.bearerTokenFile;
        message = "services.nomos.acumenEdge.bearerTokenFile must be a canonical absolute path (^[a-zA-Z0-9/_.-]+$, no traversal or //) outside /nix/store, /tmp, /var/tmp, and /dev/shm (ADR 0043).";
      }
      {
        assertion = isCleanAbsolutePath cfg.nvidiaSmiPath;
        message = "services.nomos.acumenEdge.nvidiaSmiPath must be a canonical absolute path (^[a-zA-Z0-9/_.-]+$, no traversal or //) (ADR 0043).";
      }
      {
        assertion = !(builtins.any hasForbiddenExtraArg cfg.extraArgs);
        message = "services.nomos.acumenEdge.extraArgs must not carry bearer secrets, control characters, or override validated --bind/--port/--idle-unload-secs/--bearer-token-credential flags (ADR 0043).";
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
          ++ lib.optionals (cfg.serviceMode != "turnkey") [
            "--service-mode"
            (lib.escapeShellArg cfg.serviceMode)
          ]
          ++ lib.optionals (cfg.maxRaggedTokens != null) [
            "--max-ragged-tokens"
            (toString cfg.maxRaggedTokens)
          ]
          ++ lib.optionals (cfg.vramCapMib != null) [
            "--vram-cap-mib"
            (toString cfg.vramCapMib)
          ]
          ++ escapedExtraArgs
        );
        ExecStopPost = "+${stopPostResetScript}";
        Restart = "on-failure";
      };
    };
  };
}
