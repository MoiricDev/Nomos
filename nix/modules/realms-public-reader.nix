{ config, lib, pkgs, ... }:

let
  cfg = config.services.nomos.realmsPublicReader;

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

  isSafeCustodyPath =
    path:
    isCleanAbsolutePath path
    && !(isUnderDir builtins.storeDir path)
    && !(isUnderDir "/nix/store" path)
    && !(isUnderDir "/tmp" path)
    && !(isUnderDir "/var/tmp" path)
    && !(isUnderDir "/dev/shm" path);

  pathsOverlap =
    a: b:
    isUnderDir a b || isUnderDir b a;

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

  isHexGroup = g: builtins.match "^[0-9a-fA-F]{1,4}$" g != null;

  isValidIpv6Literal =
    addr:
    if
      builtins.match "^[0-9a-fA-F:]+$" addr == null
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
        builtins.length groups == 8 && builtins.all isHexGroup groups
      else if numDcParts == 2 then
        let
          leftRaw = builtins.elemAt dcParts 0;
          rightRaw = builtins.elemAt dcParts 1;
          left = splitNonEmpty leftRaw;
          right = splitNonEmpty rightRaw;
          total = builtins.length left + builtins.length right;
        in
        !(lib.hasPrefix ":" leftRaw)
        && !(lib.hasSuffix ":" leftRaw)
        && !(lib.hasPrefix ":" rightRaw)
        && !(lib.hasSuffix ":" rightRaw)
        && total < 8
        && builtins.all isHexGroup left
        && builtins.all isHexGroup right
      else
        false;

  isValidListenAddress =
    parseIpv4Octets cfg.listenAddress != null || isValidIpv6Literal cfg.listenAddress;

  isIpv6Listen = lib.hasInfix ":" cfg.listenAddress;

  listenEndpoint =
    if isIpv6Listen then
      "[${cfg.listenAddress}]:${toString cfg.port}"
    else
      "${cfg.listenAddress}:${toString cfg.port}";

  forbiddenExtraArgPrefixes = [
    "--exposure"
    "--bearer-token-file"
    "--public-db"
    "--database"
    "--db"
    "--private-vault"
    "--vault"
    "--read-write"
    "--rw"
    "--enable-mutations"
    "--allow-write"
    "--mutate"
    "--write"
    "--bind"
    "--listen"
    "--port"
    "--admin"
    "--secret"
    "--token"
    "--api-key"
    "--credential"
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
    || lib.hasPrefix "-p=" arg
    || arg == "-w"
    || lib.hasPrefix "-w=" arg;

  escapedExtraArgs = map lib.escapeShellArg cfg.extraArgs;
in
{
  options.services.nomos.realmsPublicReader = {
    enable = lib.mkEnableOption "Nomos read-only Realms public-internet reader service (ADR 0044)";

    package = lib.mkOption {
      type = lib.types.nullOr lib.types.package;
      default = null;
      description = "Optional package providing the Realms read-only public reader binary.";
    };

    listenAddress = lib.mkOption {
      type = lib.types.str;
      default = "127.0.0.1";
      description = "Canonical IPv4 or IPv6 listen address for the Realms public reader (typically loopback behind a TLS reverse proxy).";
    };

    port = lib.mkOption {
      type = lib.types.port;
      default = 8443;
      description = "TCP listen port for the Realms public reader service.";
    };

    publicDatabaseFile = lib.mkOption {
      type = lib.types.str;
      default = "/var/lib/realms-public/realms-public.sqlite3";
      description = ''
        Canonical absolute host path to the sanitized public-only Realms SQLite database,
        mounted strictly read-only via systemd ReadOnlyPaths. Forbidden under /nix/store,
        /tmp, /var/tmp, /dev/shm, or inside privateVaultDir.
      '';
    };

    privateVaultDir = lib.mkOption {
      type = lib.types.str;
      default = "/var/lib/realms-private";
      description = ''
        Canonical absolute host path to the private Realms vault directory,
        masked from the reader mount namespace via systemd InaccessiblePaths.
      '';
    };

    extraArgs = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [ ];
      description = "Additional non-mutating, non-override CLI arguments forwarded to ExecStart.";
    };
  };

  config = lib.mkIf cfg.enable {
    assertions = [
      {
        assertion = isValidListenAddress;
        message = "services.nomos.realmsPublicReader.listenAddress (${cfg.listenAddress}) must be a canonical IPv4 or RFC 4291 IPv6 literal (ADR 0044).";
      }
      {
        assertion = isSafeCustodyPath cfg.publicDatabaseFile;
        message = "services.nomos.realmsPublicReader.publicDatabaseFile (${cfg.publicDatabaseFile}) must be a canonical absolute path (^[a-zA-Z0-9/_.-]+$, no traversal or //) outside /nix/store, /tmp, /var/tmp, and /dev/shm (ADR 0044).";
      }
      {
        assertion = isSafeCustodyPath cfg.privateVaultDir;
        message = "services.nomos.realmsPublicReader.privateVaultDir (${cfg.privateVaultDir}) must be a canonical absolute path (^[a-zA-Z0-9/_.-]+$, no traversal or //) outside /nix/store, /tmp, /var/tmp, and /dev/shm (ADR 0044).";
      }
      {
        assertion = !(pathsOverlap cfg.privateVaultDir cfg.publicDatabaseFile);
        message = "services.nomos.realmsPublicReader.publicDatabaseFile (${cfg.publicDatabaseFile}) must not reside inside or overlap privateVaultDir (${cfg.privateVaultDir}) (ADR 0044).";
      }
      {
        assertion = !(builtins.any hasForbiddenExtraArg cfg.extraArgs);
        message = "services.nomos.realmsPublicReader.extraArgs must not carry control characters, vault/secret flags, mutation flags, or override validated --exposure/--bind/--public-db/--bearer-token-file flags (ADR 0044).";
      }
    ];

    systemd.slices.nomos-realms-public-reader = {
      description = "Nomos Read-Only Realms Public Reader Slice";
      sliceConfig = {
        CPUAccounting = true;
        MemoryAccounting = true;
        IOAccounting = true;
        TasksAccounting = true;
      };
    };

    systemd.services.nomos-realms-public-reader = lib.mkIf (cfg.package != null) {
      description = "Nomos Read-Only Realms Public Internet Reader Service";
      wantedBy = [ "multi-user.target" ];
      after = [ "network-online.target" ];
      wants = [ "network-online.target" ];
      serviceConfig = {
        Type = "simple";
        Slice = "nomos-realms-public-reader.slice";
        DynamicUser = true;
        ProtectSystem = "strict";
        ProtectHome = true;
        PrivateTmp = true;
        PrivateDevices = true;
        NoNewPrivileges = true;
        LockPersonality = true;
        RestrictNamespaces = true;
        ReadOnlyPaths = [ cfg.publicDatabaseFile ];
        InaccessiblePaths = [
          cfg.privateVaultDir
          "/tmp"
          "/dev/shm"
        ];
        ExecStart = lib.concatStringsSep " " (
          [
            (lib.getExe cfg.package)
            "--exposure"
            "public-internet"
            "--bind"
            (lib.escapeShellArg listenEndpoint)
            "--public-db"
            (lib.escapeShellArg cfg.publicDatabaseFile)
          ]
          ++ escapedExtraArgs
        );
        Restart = "on-failure";
      };
    };
  };
}
