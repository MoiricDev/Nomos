{ config, lib, pkgs, ... }:
let
  cfg = config.greenInfra.observability;
  isReceiver = cfg.role == "receiver";
  loopbackEndpoint = "[::1]:${toString cfg.receiverPort}";
  bootstrapScript = pkgs.writeShellScript "fabrico11y-config-bootstrap" ''
    set -eu
    umask 077

    user=${lib.escapeShellArg cfg.user}
    data_dir=${lib.escapeShellArg cfg.dataDir}
    scratch_dir=${lib.escapeShellArg cfg.scratchDir}
    spindle_cfg=${lib.escapeShellArg cfg.spindleConfigFile}
    server_cfg=${lib.escapeShellArg (if cfg.serverConfigFile == null then "" else cfg.serverConfigFile)}
    loopback_ep=${lib.escapeShellArg loopbackEndpoint}
    node_cred=${lib.escapeShellArg cfg.nodeCredentialFile}
    reader_cred=${lib.escapeShellArg cfg.readerCredentialFile}
    authority_file=${lib.escapeShellArg cfg.authorityFile}
    nodes_file=${lib.escapeShellArg cfg.enrolledNodesFile}

    uid="$(${pkgs.coreutils}/bin/id -u "$user")"
    gid="$(${pkgs.coreutils}/bin/id -g "$user")"
    socket_path="/run/user/$uid/spindle/spindle.sock"
    spindle_storage="$data_dir/spindle"

    ${pkgs.coreutils}/bin/install -d -m 0700 -o "$uid" -g "$gid" \
      /var/lib/fabrico11y "$data_dir" "$scratch_dir" "$spindle_storage"

    if [ ! -f "$spindle_cfg" ]; then
      tmp_spindle="$spindle_cfg.tmp.$$"
      if [ -r "$authority_file" ] && [ -f "$node_cred" ]; then
        authority="$(${pkgs.coreutils}/bin/tr -d '\r\n' < "$authority_file")"
      else
        authority=""
      fi

      if [ -n "$authority" ]; then
        ${pkgs.jq}/bin/jq -n \
          --arg socket "$socket_path" \
          --arg storage "$spindle_storage" \
          --arg endpoint "$loopback_ep" \
          --arg authority "$authority" \
          --arg cred "$node_cred" \
          '{
            socket: $socket,
            storage: $storage,
            quota_bytes: 67108864,
            forwarding: {
              endpoint: $endpoint,
              credential_file: $cred,
              authority: $authority,
              reclaim_confirmed: false
            },
            max_connections: 16,
            client_timeout_ms: 500,
            files: [],
            journal: null,
            host: { interval_ms: 10000, filesystems: ["/var/lib/fabrico11y"] }
          }' > "$tmp_spindle"
      else
        ${pkgs.jq}/bin/jq -n \
          --arg socket "$socket_path" \
          --arg storage "$spindle_storage" \
          '{
            socket: $socket,
            storage: $storage,
            quota_bytes: 67108864,
            max_connections: 16,
            client_timeout_ms: 500,
            files: [],
            journal: null,
            host: { interval_ms: 10000, filesystems: ["/var/lib/fabrico11y"] }
          }' > "$tmp_spindle"
      fi

      ${pkgs.coreutils}/bin/chown "$uid:$gid" "$tmp_spindle"
      ${pkgs.coreutils}/bin/chmod 0600 "$tmp_spindle"
      ${pkgs.coreutils}/bin/mv -n "$tmp_spindle" "$spindle_cfg"
      ${pkgs.coreutils}/bin/rm -f "$tmp_spindle"
    fi

    ${lib.optionalString isReceiver ''
      canonical_dir="$data_dir/canonical"
      projection_dir="$data_dir/projection"
      ${pkgs.coreutils}/bin/install -d -m 0700 -o "$uid" -g "$gid" \
        "$canonical_dir" "$projection_dir"

      if [ -n "$server_cfg" ] && [ ! -f "$server_cfg" ]; then
        tmp_server="$server_cfg.tmp.$$"
        if [ -r "$nodes_file" ]; then
          nodes_json="$(${pkgs.jq}/bin/jq -c '.' "$nodes_file")"
        else
          nodes_json="$(${pkgs.jq}/bin/jq -nc --arg cred "$node_cred" \
            '[{ origin: "REPLACE_WITH_ENROLLED_ORIGIN", credential_file: $cred }]')"
        fi

        ${pkgs.jq}/bin/jq -n \
          --arg listen "$loopback_ep" \
          --arg storage "$canonical_dir" \
          --arg projection "$projection_dir" \
          --arg reader_cred "$reader_cred" \
          --argjson nodes "$nodes_json" \
          '{
            listen: $listen,
            storage: $storage,
            projection: $projection,
            quota_bytes: 2147483648,
            projection_quota_bytes: 2147483648,
            reader_credential_file: $reader_cred,
            nodes: $nodes,
            engine_endpoint: null,
            max_connections: 16
          }' > "$tmp_server"

        ${pkgs.coreutils}/bin/chown "$uid:$gid" "$tmp_server"
        ${pkgs.coreutils}/bin/chmod 0600 "$tmp_server"
        ${pkgs.coreutils}/bin/mv -n "$tmp_server" "$server_cfg"
        ${pkgs.coreutils}/bin/rm -f "$tmp_server"
      fi
    ''}
  '';
in
{
  options.greenInfra.observability = {
    enable = lib.mkEnableOption "FabricO11y v0.1.0-alpha.2 telemetry custody stack";
    role = lib.mkOption {
      type = lib.types.enum [ "receiver" "collector" ];
      default = "collector";
      description = "Node telemetry role: canonical receiver on node-observability or forwarding collector elsewhere.";
    };
    user = lib.mkOption {
      type = lib.types.str;
      default = "fabrico11y";
      description = "Dedicated service account running user-manager Spindle & Fabric collector.";
    };
    dataDir = lib.mkOption {
      type = lib.types.str;
      default = "/var/lib/fabrico11y/collector";
      description = "Persistent non-tmpfs directory for redb and ZSTD Parquet telemetry partitions.";
    };
    scratchDir = lib.mkOption {
      type = lib.types.str;
      default = "/var/lib/fabrico11y/scratch";
      description = "Persistent non-tmpfs scratch directory for FabricO11y.";
    };
    spindleConfigFile = lib.mkOption {
      type = lib.types.str;
      default = "/var/lib/fabrico11y/spindle.json";
      description = "Private host Spindle JSON configuration outside the Nix store.";
    };
    serverConfigFile = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = "/var/lib/fabrico11y/server.json";
      description = "Private canonical receiver JSON configuration outside the Nix store (used only when role == receiver).";
    };
    receiverPort = lib.mkOption {
      type = lib.types.port;
      default = 17440;
      description = "TCP wire-protocol port exposed over wg0 on node-observability for FabricO11y canonical ingestion.";
    };
    receiverEndpoint = lib.mkOption {
      type = lib.types.str;
      default = "[fd10:100::4]:17440";
      description = "Canonical FabricO11y wg0 TCP ingest endpoint on node-observability for collector forwarding.";
    };
    nodeCredentialFile = lib.mkOption {
      type = lib.types.str;
      default = "/etc/green-infra/creds/fabrico11y-node.token";
      description = "Private node ingestion credential file outside the Nix store (mode 0600, owned by fabrico11y).";
    };
    readerCredentialFile = lib.mkOption {
      type = lib.types.str;
      default = "/etc/green-infra/creds/fabrico11y-reader.token";
      description = "Private canonical reader credential file outside the Nix store (mode 0600, owned by fabrico11y).";
    };
    authorityFile = lib.mkOption {
      type = lib.types.str;
      default = "/etc/green-infra/creds/fabrico11y-authority";
      description = "Optional host-local file holding the enrolled canonical receiver authority ID for collector forwarding.";
    };
    enrolledNodesFile = lib.mkOption {
      type = lib.types.str;
      default = "/etc/green-infra/creds/fabrico11y-nodes.json";
      description = "Optional JSON array of {origin, credential_file} node grants outside the Nix store for receiver bootstrap.";
    };
  };

  config = lib.mkIf cfg.enable {
    users.groups.${cfg.user} = {};
    users.users.${cfg.user} = {
      isNormalUser = true;
      group = cfg.user;
      createHome = false;
      linger = true;
    };

    systemd.tmpfiles.rules = [
      "d /var/lib/fabrico11y 0700 ${cfg.user} ${cfg.user} -"
      "d ${cfg.dataDir} 0700 ${cfg.user} ${cfg.user} -"
      "d ${cfg.scratchDir} 0700 ${cfg.user} ${cfg.user} -"
    ];

    networking.firewall.interfaces.wg0.allowedTCPPorts =
      lib.mkIf isReceiver [ cfg.receiverPort ];

    # Render private JSON configs outside /nix/store (mode 0600) before user-manager starts Spindle/Server,
    # and bridge wg0 <-> [::1] via systemd-socket-proxyd because FabricO11y v0.1.0-alpha.2 enforces loopback-only sockets.
    systemd.sockets = lib.mkMerge [
      (lib.mkIf isReceiver {
        fabrico11y-wg0-ingress = {
          description = "FabricO11y wg0 TCP ingress socket forwarding to loopback fabric-server";
          wantedBy = [ "sockets.target" ];
          after = [ "network-online.target" "systemd-networkd.service" ];
          listenStreams = [ cfg.receiverEndpoint ];
          socketConfig.FreeBind = true;
        };
      })
      (lib.mkIf (!isReceiver) {
        fabrico11y-wg0-egress = {
          description = "FabricO11y loopback forwarding socket bridging Spindle to node-observability over wg0";
          wantedBy = [ "sockets.target" ];
          listenStreams = [ loopbackEndpoint ];
        };
      })
    ];

    systemd.services = lib.mkMerge [
      {
        fabrico11y-config-bootstrap = {
          description = "Bootstrap private FabricO11y JSON configs outside /nix/store";
          wantedBy = [ "multi-user.target" ];
          after = [ "local-fs.target" "systemd-tmpfiles-setup.service" ];
          before = [ "user@.service" ];
          serviceConfig = {
            Type = "oneshot";
            RemainAfterExit = true;
            ExecStart = bootstrapScript;
          };
        };
      }
      (lib.mkIf isReceiver {
        fabrico11y-wg0-ingress = {
          description = "FabricO11y wg0-to-loopback canonical receiver proxy";
          requires = [ "fabrico11y-wg0-ingress.socket" ];
          after = [ "fabrico11y-wg0-ingress.socket" ];
          serviceConfig = {
            ExecStart = "${pkgs.systemd}/lib/systemd/systemd-socket-proxyd ${loopbackEndpoint}";
            DynamicUser = true;
            PrivateTmp = true;
            NoNewPrivileges = true;
          };
        };
      })
      (lib.mkIf (!isReceiver) {
        fabrico11y-wg0-egress = {
          description = "FabricO11y loopback-to-wg0 collector forwarding proxy";
          requires = [ "fabrico11y-wg0-egress.socket" ];
          after = [ "fabrico11y-wg0-egress.socket" "network-online.target" ];
          serviceConfig = {
            ExecStart = "${pkgs.systemd}/lib/systemd/systemd-socket-proxyd ${cfg.receiverEndpoint}";
            DynamicUser = true;
            PrivateTmp = true;
            NoNewPrivileges = true;
          };
        };
      })
    ];

    services.fabrico11y = {
      enable = true;
      user = cfg.user;
      dataDir = cfg.dataDir;
      scratchDir = cfg.scratchDir;
      spindleConfigFile = cfg.spindleConfigFile;
      serverConfigFile = if isReceiver then cfg.serverConfigFile else null;
    };
  };
}
