{ config, lib, pkgs, ... }:

let
  cfg = config.services.nomos.fabrico11yCloudStore;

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

  isVolatileOrStorePath =
    path:
    isUnderDir builtins.storeDir path
    || isUnderDir "/nix/store" path
    || isUnderDir "/tmp" path
    || isUnderDir "/var/tmp" path
    || isUnderDir "/dev/shm" path
    || isUnderDir "/run/shm" path;

  isSafeCanonicalDataDir =
    path:
    isCleanAbsolutePath path
    && !(isVolatileOrStorePath path)
    && isUnderDir "/var/lib/fabrico11y" path;

  isSafeCredentialPath =
    path:
    isCleanAbsolutePath path
    && !(isVolatileOrStorePath path);

  isValidOriginId =
    id:
    builtins.match "^[a-zA-Z0-9_-]{1,64}$" id != null;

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

  padHex4 =
    g:
    let
      low = lib.toLower g;
      padLen = 4 - builtins.stringLength low;
    in
    (lib.concatStrings (lib.genList (_: "0") padLen)) + low;

  expandIpv6Groups =
    addr:
    if
      builtins.match "^[0-9a-fA-F:]+$" addr == null
      || builtins.match ".*:::.*" addr != null
    then
      null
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
        if builtins.length groups == 8 && builtins.all isHexGroup groups then
          map padHex4 groups
        else
          null
      else if numDcParts == 2 then
        let
          leftRaw = builtins.elemAt dcParts 0;
          rightRaw = builtins.elemAt dcParts 1;
          left = splitNonEmpty leftRaw;
          right = splitNonEmpty rightRaw;
          total = builtins.length left + builtins.length right;
          zeros = lib.genList (_: "0000") (8 - total);
        in
        if
          !(lib.hasPrefix ":" leftRaw)
          && !(lib.hasSuffix ":" leftRaw)
          && !(lib.hasPrefix ":" rightRaw)
          && !(lib.hasSuffix ":" rightRaw)
          && total < 8
          && builtins.all isHexGroup left
          && builtins.all isHexGroup right
        then
          (map padHex4 left) ++ zeros ++ (map padHex4 right)
        else
          null
      else
        null;

  ipv4Octets = parseIpv4Octets cfg.listenAddress;
  ipv6Groups = expandIpv6Groups cfg.listenAddress;

  isApprovedListenAddress =
    (ipv4Octets != null && builtins.elemAt ipv4Octets 0 == 127)
    || (
      ipv6Groups != null
      && (
        ipv6Groups == [ "0000" "0000" "0000" "0000" "0000" "0000" "0000" "0001" ]
        || lib.take 3 ipv6Groups == [ "fd4e" "6f6d" "6f73" ]
      )
    );

  isIpv6Listen = lib.hasInfix ":" cfg.listenAddress;

  listenEndpoint =
    if isIpv6Listen then
      "[${cfg.listenAddress}]:${toString cfg.port}"
    else
      "${cfg.listenAddress}:${toString cfg.port}";

  isPersistentFsType =
    !(builtins.elem (lib.toLower cfg.persistentDiskFsType) [
      "tmpfs"
      "ramfs"
      "devtmpfs"
    ])
    && builtins.match "^[a-z0-9._-]+$" cfg.persistentDiskFsType != null;

  originIds = map (o: o.originId) cfg.enrolledOrigins;
  credentialFiles = map (o: o.credentialFile) cfg.enrolledOrigins;
  allCredentialFiles = credentialFiles ++ [ cfg.readerCredentialFile ];
  resolvedFabricBin =
    if cfg.package != null then
      lib.getExe' cfg.package "fabric-server"
    else
      cfg.executablePath;
  resolvedSpindleBin =
    if cfg.spindleSelf.package != null then
      lib.getExe' cfg.spindleSelf.package "spindle"
    else
      cfg.spindleSelf.executablePath;

  hasUniqueStrings = xs: builtins.length (lib.unique xs) == builtins.length xs;

  sortedOrigins = builtins.sort (a: b: a.originId < b.originId) cfg.enrolledOrigins;

  originSubmodule = lib.types.submodule {
    options = {
      originId = lib.mkOption {
        type = lib.types.str;
        description = "Unique Spindle origin identifier ([a-zA-Z0-9_-]{1,64}).";
      };
      credentialFile = lib.mkOption {
        type = lib.types.str;
        description = "Canonical absolute path to the origin's 0600 credential file outside /nix/store and volatile tmpfs.";
      };
    };
  };

  serverConfigJson = builtins.toJSON {
    listen = listenEndpoint;
    storage = "${cfg.dataDir}/canonical";
    projection = "${cfg.dataDir}/projection";
    quota_bytes = cfg.quotaBytes;
    projection_quota_bytes = cfg.projectionQuotaBytes;
    reader_credential_file = cfg.readerCredentialFile;
    nodes = map (o: {
      origin = o.originId;
      credential_file = o.credentialFile;
    }) sortedOrigins;
    engine_endpoint = cfg.engineEndpoint;
    max_connections = cfg.maxConnections;
  };

  snapshotScript = pkgs.writeShellScript "nomos-fabrico11y-zstd-snapshot" ''
    set -euo pipefail
    SCRATCH_DIR=${lib.escapeShellArg "${cfg.dataDir}/scratch"}
    ARCHIVE="$SCRATCH_DIR/fabrico11y-snapshot.tar.zst"
    STAMP_FILE="$SCRATCH_DIR/last-uploaded.sha256"
    mkdir -p "$SCRATCH_DIR" "$SCRATCH_DIR/gcloud-config"
    CURRENT_STAMP="$(
      ${pkgs.findutils}/bin/find \
        ${lib.escapeShellArg "${cfg.dataDir}/canonical"} \
        ${lib.escapeShellArg "${cfg.dataDir}/projection"} \
        ${lib.escapeShellArg "${cfg.dataDir}/telemetry"} \
        -maxdepth 2 -printf '%P:%s:%T@\n' 2>/dev/null \
      | ${pkgs.coreutils}/bin/sort \
      | ${pkgs.coreutils}/bin/sha256sum \
      | ${pkgs.coreutils}/bin/cut -d' ' -f1
    )"
    if [ -f "$STAMP_FILE" ] && [ "$(${pkgs.coreutils}/bin/cat "$STAMP_FILE")" = "$CURRENT_STAMP" ]; then
      exit 0
    fi
    ${lib.getExe pkgs.gnutar} --use-compress-program="${lib.getExe pkgs.zstd} -T2 -3" \
      -cf "$ARCHIVE.tmp" \
      -C ${lib.escapeShellArg cfg.dataDir} \
      canonical projection telemetry
    mv -f "$ARCHIVE.tmp" "$ARCHIVE"
    if [ -x "${cfg.gcsSnapshotBackup.gcloudPackage}/bin/gcloud" ]; then
      "${cfg.gcsSnapshotBackup.gcloudPackage}/bin/gcloud" storage cp --quiet \
        "$ARCHIVE" \
        ${lib.escapeShellArg "${cfg.gcsSnapshotBackup.gcsDestination}/fabrico11y-latest.tar.zst"}
      printf '%s\n' "$CURRENT_STAMP" > "$STAMP_FILE.tmp"
      mv -f "$STAMP_FILE.tmp" "$STAMP_FILE"
    fi
  '';
in
{
  options.services.nomos.fabrico11yCloudStore = {
    enable = lib.mkEnableOption "Nomos iterable Google Cloud FabricO11y canonical observability store";

    package = lib.mkOption {
      type = lib.types.nullOr lib.types.package;
      default = null;
      description = "Optional package providing the fabric-server binary.";
    };

    executablePath = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = null;
      description = "Optional clean absolute path to a pre-staged fabric-server binary when package is null.";
    };

    dataDir = lib.mkOption {
      type = lib.types.str;
      default = "/var/lib/fabrico11y";
      description = "Canonical persistent mount directory (/var/lib/fabrico11y) holding canonical, projection, and telemetry subdirectories.";
    };

    readerCredentialFile = lib.mkOption {
      type = lib.types.str;
      default = "/var/lib/fabrico11y/credentials/reader.tok";
      description = "Canonical absolute path to the 0600 reader credential file outside /nix/store, /tmp, /var/tmp, /dev/shm, and /run/shm.";
    };

    engineEndpoint = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = null;
      description = "Optional upstream FabricO11y query/engine endpoint (null for standalone canonical store).";
    };

    detachedPersistentDisk = lib.mkOption {
      type = lib.types.bool;
      default = true;
      description = "Require backing by a non-auto-delete detached persistent disk.";
    };

    managePersistentMount = lib.mkOption {
      type = lib.types.bool;
      default = true;
      description = "Declare the NixOS fileSystems entry mounting persistentDiskDevice at dataDir.";
    };

    persistentDiskDevice = lib.mkOption {
      type = lib.types.str;
      default = "/dev/disk/by-id/google-fabrico11y-canonical-01";
      description = "Clean absolute block-device path for the detached canonical persistent disk.";
    };

    persistentDiskFsType = lib.mkOption {
      type = lib.types.str;
      default = "ext4";
      description = "Persistent filesystem type for dataDir (tmpfs and ramfs forbidden).";
    };

    listenAddress = lib.mkOption {
      type = lib.types.str;
      default = "127.0.0.1";
      description = "Loopback (127.0.0.0/8, ::1) or Nomos WireGuard ULA (fd4e:6f6d:6f73::/48) listener address.";
    };

    port = lib.mkOption {
      type = lib.types.port;
      default = 17440;
      description = "TCP listener port for FabricO11y Spindle sessions.";
    };

    maxConnections = lib.mkOption {
      type = lib.types.int;
      default = 32;
      description = "Concurrent Spindle session limit (1..=32).";
    };

    memoryMax = lib.mkOption {
      type = lib.types.str;
      default = "4G";
      description = "Systemd MemoryMax cgroup ceiling for nomos-fabrico11y-store.service (e.g. 1536M on 2 GiB e2-small Spot or 4G on 8 GiB e2-standard-2).";
    };

    quotaBytes = lib.mkOption {
      type = lib.types.int;
      default = 17179869184;
      description = "Canonical append-only store quota in bytes (> 0).";
    };

    projectionQuotaBytes = lib.mkOption {
      type = lib.types.int;
      default = 17179869184;
      description = "Materialized projection store quota in bytes (> 0).";
    };

    spotTerminationAction = lib.mkOption {
      type = lib.types.str;
      default = "STOP";
      description = "Iterable GCE Spot preemption action (must equal STOP).";
    };

    autoDeleteDataDisk = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = "Whether GCE auto-deletes the detached persistent data disk on VM deletion (must be false).";
    };

    enrolledOrigins = lib.mkOption {
      type = lib.types.listOf originSubmodule;
      default = [ ];
      description = "Distinct enrolled Spindle origins (1..=32) with distinct 0600 credential file paths.";
    };

    spindleSelf = {
      enable = lib.mkEnableOption "Dedicated self-telemetry Spindle agent forwarding into the local FabricO11y store";

      package = lib.mkOption {
        type = lib.types.nullOr lib.types.package;
        default = null;
        description = "Optional package providing the spindle binary.";
      };

      executablePath = lib.mkOption {
        type = lib.types.nullOr lib.types.str;
        default = null;
        description = "Optional clean absolute path to a pre-staged spindle binary when package is null.";
      };

      configFile = lib.mkOption {
        type = lib.types.str;
        default = "/var/lib/fabrico11y/spindle-self.json";
        description = "Clean absolute path to the Spindle self-telemetry configuration JSON.";
      };

      socketPath = lib.mkOption {
        type = lib.types.str;
        default = "/run/fabrico11y/spindle-self.sock";
        description = "Clean absolute runtime Unix socket path for FABRIC_SELF_TELEMETRY_SOCKET.";
      };

      originIds = lib.mkOption {
        type = lib.types.listOf lib.types.str;
        default = [ ];
        description = "Enrolled Spindle origin IDs excluded from receiver self-telemetry to prevent recursive feedback (exported as FABRIC_SELF_TELEMETRY_ORIGINS).";
      };
    };

    gcsSnapshotBackup = {
      enable = lib.mkEnableOption "Periodic ZSTD canonical+projection snapshot sync to Google Cloud Storage";

      gcsDestination = lib.mkOption {
        type = lib.types.str;
        default = "gs://moiric-offload-cache/fabrico11y-backups";
        description = "Destination gs:// prefix for periodic ZSTD canonical store backups.";
      };

      calendar = lib.mkOption {
        type = lib.types.str;
        default = "*:0/30";
        description = "systemd OnCalendar schedule for ZSTD snapshot archival.";
      };

      gcloudPackage = lib.mkOption {
        type = lib.types.package;
        default = pkgs.google-cloud-sdk;
        description = "Package providing gcloud for gs:// snapshot uploads.";
      };
    };
  };

  config = lib.mkIf cfg.enable {
    assertions = [
      {
        assertion = isSafeCanonicalDataDir cfg.dataDir;
        message = "services.nomos.fabrico11yCloudStore.dataDir (${cfg.dataDir}) must be a clean absolute path under /var/lib/fabrico11y outside /tmp, /var/tmp, /dev/shm, /run/shm, and /nix/store.";
      }
      {
        assertion = isSafeCredentialPath cfg.readerCredentialFile;
        message = "services.nomos.fabrico11yCloudStore.readerCredentialFile (${cfg.readerCredentialFile}) must be a clean absolute path outside /nix/store, /tmp, /var/tmp, /dev/shm, and /run/shm.";
      }
      {
        assertion = cfg.detachedPersistentDisk && isCleanAbsolutePath cfg.persistentDiskDevice && isPersistentFsType;
        message = "services.nomos.fabrico11yCloudStore requires detachedPersistentDisk = true, a clean absolute persistentDiskDevice (${cfg.persistentDiskDevice}), and a non-tmpfs persistentDiskFsType (${cfg.persistentDiskFsType}).";
      }
      {
        assertion = cfg.quotaBytes > 0 && cfg.projectionQuotaBytes > 0;
        message = "services.nomos.fabrico11yCloudStore quotaBytes and projectionQuotaBytes must both exceed zero.";
      }
      {
        assertion = cfg.maxConnections >= 1 && cfg.maxConnections <= 32;
        message = "services.nomos.fabrico11yCloudStore.maxConnections (${toString cfg.maxConnections}) must satisfy 1 <= maxConnections <= 32.";
      }
      {
        assertion = isApprovedListenAddress;
        message = "services.nomos.fabrico11yCloudStore.listenAddress (${cfg.listenAddress}) must be loopback or inside fd4e:6f6d:6f73::/48 (0.0.0.0 and [::] forbidden).";
      }
      {
        assertion = cfg.spotTerminationAction == "STOP" && !cfg.autoDeleteDataDisk;
        message = "services.nomos.fabrico11yCloudStore requires spotTerminationAction = \"STOP\" and autoDeleteDataDisk = false for iterable persistent custody.";
      }
      {
        assertion = builtins.length cfg.enrolledOrigins >= 1 && builtins.length cfg.enrolledOrigins <= 32;
        message = "services.nomos.fabrico11yCloudStore.enrolledOrigins must contain between 1 and 32 enrolled Spindle origins.";
      }
      {
        assertion = builtins.all isValidOriginId originIds && hasUniqueStrings originIds;
        message = "services.nomos.fabrico11yCloudStore.enrolledOrigins requires distinct originId values matching ^[a-zA-Z0-9_-]{1,64}$.";
      }
      {
        assertion = builtins.all isSafeCredentialPath credentialFiles && hasUniqueStrings allCredentialFiles;
        message = "services.nomos.fabrico11yCloudStore requires distinct clean absolute readerCredentialFile and enrolledOrigins[*].credentialFile paths outside /nix/store, /tmp, /var/tmp, /dev/shm, and /run/shm with zero inline secrets.";
      }
      {
        assertion = cfg.executablePath == null || isSafeCredentialPath cfg.executablePath;
        message = "services.nomos.fabrico11yCloudStore.executablePath must be a clean non-volatile absolute path when set.";
      }
      {
        assertion =
          !cfg.spindleSelf.enable
          || (
            isSafeCredentialPath cfg.spindleSelf.configFile
            && isSafeCredentialPath cfg.spindleSelf.socketPath
            && (cfg.spindleSelf.executablePath == null || isSafeCredentialPath cfg.spindleSelf.executablePath)
            && builtins.all (id: builtins.elem id originIds) cfg.spindleSelf.originIds
          );
        message = "services.nomos.fabrico11yCloudStore.spindleSelf requires clean non-volatile configFile, socketPath, executablePath, and originIds enrolled in enrolledOrigins.";
      }
      {
        assertion =
          !(cfg.gcsSnapshotBackup.enable)
          || lib.hasPrefix "gs://" cfg.gcsSnapshotBackup.gcsDestination;
        message = "services.nomos.fabrico11yCloudStore.gcsSnapshotBackup.gcsDestination must start with gs://.";
      }
      {
        assertion =
          !(
            (config.fileSystems ? ${cfg.dataDir})
            && builtins.elem "data=journal" (config.fileSystems.${cfg.dataDir}.options or [ ])
          );
        message = "services.nomos.fabrico11yCloudStore rejects deprecated ext4 data=journal mount option on ${cfg.dataDir}.";
      }
    ];

    fileSystems = lib.mkIf (cfg.managePersistentMount && isSafeCanonicalDataDir cfg.dataDir) {
      ${cfg.dataDir} = {
        device = cfg.persistentDiskDevice;
        fsType = cfg.persistentDiskFsType;
        options = [
          "noatime"
          "lazytime"
          "nofail"
        ];
      };
    };

    users.groups.fabrico11y = { };
    users.users.fabrico11y = {
      isSystemUser = true;
      group = "fabrico11y";
      home = "/var/empty";
      description = "Nomos FabricO11y canonical store service user";
    };

    environment.etc."nomos/fabrico11y-server.json".text = serverConfigJson;

    systemd.tmpfiles.rules = lib.mkIf (isSafeCanonicalDataDir cfg.dataDir) [
      "d ${cfg.dataDir} 0700 fabrico11y fabrico11y -"
      "d ${cfg.dataDir}/canonical 0700 fabrico11y fabrico11y -"
      "d ${cfg.dataDir}/projection 0700 fabrico11y fabrico11y -"
      "d ${cfg.dataDir}/telemetry 0700 fabrico11y fabrico11y -"
      "d ${cfg.dataDir}/collector 0700 fabrico11y fabrico11y -"
      "d ${cfg.dataDir}/scratch 0700 fabrico11y fabrico11y -"
      "d ${cfg.dataDir}/backups 0700 fabrico11y fabrico11y -"
      "d ${cfg.dataDir}/credentials 0700 fabrico11y fabrico11y -"
      "Z ${cfg.dataDir} - fabrico11y fabrico11y -"
    ];

    systemd.slices.nomos-fabrico11y-store = {
      description = "Nomos Iterable FabricO11y Canonical Store Slice";
      sliceConfig = {
        CPUAccounting = true;
        MemoryAccounting = true;
        IOAccounting = true;
        TasksAccounting = true;
      };
    };

    systemd.services.nomos-fabrico11y-store = lib.mkIf (resolvedFabricBin != null) {
      description = "Nomos Iterable Cloud FabricO11y Multi-Session Store";
      wantedBy = [ "multi-user.target" ];
      after = [ "network-online.target" ];
      wants = [ "network-online.target" ];
      unitConfig = {
        RequiresMountsFor = [ cfg.dataDir ];
      };
      serviceConfig = {
        Type = "simple";
        Slice = "nomos-fabrico11y-store.slice";
        User = "fabrico11y";
        Group = "fabrico11y";
        UMask = "0077";
        LimitNOFILE = 65536;
        ProtectSystem = "strict";
        ProtectHome = true;
        PrivateTmp = true;
        PrivateDevices = true;
        NoNewPrivileges = true;
        LockPersonality = true;
        RestrictNamespaces = true;
        MemoryMax = cfg.memoryMax;
        TasksMax = 128;
        Environment =
          lib.optional cfg.spindleSelf.enable "FABRIC_SELF_TELEMETRY_SOCKET=${cfg.spindleSelf.socketPath}"
          ++ lib.optional (cfg.spindleSelf.enable && cfg.spindleSelf.originIds != [ ])
            "FABRIC_SELF_TELEMETRY_ORIGINS=${lib.concatStringsSep "," cfg.spindleSelf.originIds}";
        ReadWritePaths = [ cfg.dataDir ];
        ReadOnlyPaths = map (p: "-${p}") allCredentialFiles;
        InaccessiblePaths = [
          "/tmp"
          "/dev/shm"
        ];
        ExecStart = "${resolvedFabricBin} serve /etc/nomos/fabrico11y-server.json";
        Restart = "always";
        RestartSec = "2s";
      };
    };

    systemd.services.nomos-fabrico11y-spindle-self =
      lib.mkIf (cfg.spindleSelf.enable && resolvedSpindleBin != null) {
        description = "Nomos Self-Telemetry Spindle Forwarder for FabricO11y Store";
        wantedBy = [ "multi-user.target" ];
        after = [ "nomos-fabrico11y-store.service" ];
        wants = [ "nomos-fabrico11y-store.service" ];
        unitConfig = {
          RequiresMountsFor = [ cfg.dataDir ];
          ConditionPathExists = cfg.spindleSelf.configFile;
        };
        serviceConfig = {
          Type = "simple";
          Slice = "nomos-fabrico11y-store.slice";
          User = "fabrico11y";
          Group = "fabrico11y";
          UMask = "0077";
          LimitNOFILE = 65536;
          RuntimeDirectory = "fabrico11y";
          ProtectSystem = "strict";
          ProtectHome = true;
          PrivateTmp = true;
          PrivateDevices = true;
          NoNewPrivileges = true;
          LockPersonality = true;
          RestrictNamespaces = true;
          ReadWritePaths = [ "${cfg.dataDir}/telemetry" ];
          ReadOnlyPaths = [ cfg.spindleSelf.configFile ];
          InaccessiblePaths = [
            "/tmp"
            "/dev/shm"
          ];
          ExecStart = "${resolvedSpindleBin} serve ${lib.escapeShellArg cfg.spindleSelf.configFile}";
          Restart = "always";
          RestartSec = "2s";
        };
      };

    systemd.services.nomos-fabrico11y-zstd-snapshot = lib.mkIf cfg.gcsSnapshotBackup.enable {
      description = "Nomos FabricO11y Canonical+Projection ZSTD GCS Snapshot";
      unitConfig = {
        RequiresMountsFor = [ cfg.dataDir ];
      };
      serviceConfig = {
        Type = "oneshot";
        Slice = "nomos-fabrico11y-store.slice";
        User = "fabrico11y";
        Group = "fabrico11y";
        CPUWeight = 50;
        CPUSchedulingPolicy = "idle";
        IOSchedulingClass = "idle";
        PrivateTmp = true;
        NoNewPrivileges = true;
        Environment = [
          "HOME=${cfg.dataDir}/scratch"
          "TMPDIR=${cfg.dataDir}/scratch"
          "CLOUDSDK_CONFIG=${cfg.dataDir}/scratch/gcloud-config"
        ];
        ReadWritePaths = [
          "${cfg.dataDir}/scratch"
          "${cfg.dataDir}/backups"
        ];
        ReadOnlyPaths = [
          "${cfg.dataDir}/canonical"
          "${cfg.dataDir}/projection"
          "${cfg.dataDir}/telemetry"
        ];
        InaccessiblePaths = [
          "/tmp"
          "/dev/shm"
        ];
        ExecStart = "${snapshotScript}";
      };
    };

    systemd.timers.nomos-fabrico11y-zstd-snapshot = lib.mkIf cfg.gcsSnapshotBackup.enable {
      description = "Periodic ZSTD GCS Snapshot Timer for FabricO11y Canonical Store";
      wantedBy = [ "timers.target" ];
      timerConfig = {
        OnCalendar = cfg.gcsSnapshotBackup.calendar;
        Persistent = true;
        RandomizedDelaySec = "60s";
      };
    };
  };
}
