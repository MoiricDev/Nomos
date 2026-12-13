{ config, lib, ... }:

let
  cfg = config.greenInfra.wireguard;
in
{
  options.greenInfra.wireguard = {
    enable = lib.mkEnableOption "green-infra Pure-IPv6 WireGuard wg0 overlay";

    address = lib.mkOption {
      type = lib.types.str;
      description = "Node IPv6 address inside fd10:100::/64 (e.g. fd10:100::1/64).";
    };

    listenPort = lib.mkOption {
      type = lib.types.nullOr lib.types.port;
      default = null;
      description = "UDP listen port (51820 on node-ctrl hub only).";
    };

    privateKeyFile = lib.mkOption {
      type = lib.types.str;
      default = "/run/credentials/systemd-networkd.service/wg0-private-key";
      description = "Path to WireGuard private key provisioned via systemd LoadCredential.";
    };

    peers = lib.mkOption {
      type = lib.types.listOf (lib.types.submodule {
        options = {
          publicKey = lib.mkOption { type = lib.types.str; };
          allowedIPs = lib.mkOption { type = lib.types.listOf lib.types.str; };
          endpoint = lib.mkOption {
            type = lib.types.nullOr lib.types.str;
            default = null;
          };
        };
      });
      default = [ ];
    };
  };

  config = lib.mkIf cfg.enable {
    systemd.network.netdevs."50-wg0" = {
      netdevConfig = {
        Kind = "wireguard";
        Name = "wg0";
        MTUBytes = "1360";
      };
      wireguardConfig = {
        PrivateKeyFile = cfg.privateKeyFile;
      } // lib.optionalAttrs (cfg.listenPort != null) {
        ListenPort = cfg.listenPort;
      };
      wireguardPeers = map (p: {
        PublicKey = p.publicKey;
        AllowedIPs = p.allowedIPs;
        PersistentKeepalive = 25;
      } // lib.optionalAttrs (p.endpoint != null) {
        Endpoint = p.endpoint;
      }) cfg.peers;
    };

    systemd.network.networks."50-wg0" = {
      matchConfig.Name = "wg0";
      address = [ cfg.address ];
      networkConfig.IPv6AcceptRA = false;
    };

    networking.firewall.allowedUDPPorts =
      lib.optional (cfg.listenPort != null) cfg.listenPort;
  };
}
