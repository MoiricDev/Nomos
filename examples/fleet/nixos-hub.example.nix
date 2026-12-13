# Synthetic NixOS mesh hub template consuming Nomos modules.
# Wire `nomos-loom` via `pkgs` from your pinned flake input.
{ config, pkgs, ... }:

{
  imports = [
    # In a private fleet flake, import:
    # nomos.nixosModules.default
  ];

  services.nomos.baseIpv6.enable = true;

  services.nomos.secrets = {
    enable = true;
    enableTpm2 = false;
  };

  services.nomos.mesh = {
    enable = true;
    ulaPrefix = "fd4e:6f6d:6f73::/48";
    addresses = [ "fd4e:6f6d:6f73::1/48" ];
    privateKeyFile = "/run/credentials/wg-nomos/private.key";
    allowedTcpPorts = [ 7440 ];
    allowedUdpPorts = [ 7443 ];
    deadmanRollback.enable = true;
    peers = [
      {
        publicKey = "BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB=";
        allowedIPs = [ "fd4e:6f6d:6f73::2/128" ];
      }
      {
        publicKey = "CCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCC=";
        allowedIPs = [ "fd4e:6f6d:6f73::3/128" ];
      }
    ];
  };

  services.nomos.loom = {
    enable = true;
    package = pkgs.nomos-loom;
    listenAddress = "[fd4e:6f6d:6f73::1]:7440";
    quicListenAddress = "[fd4e:6f6d:6f73::1]:7443";
    nodeName = "hub-01";
    behindTlsProxy = true;
    credentials = {
      "vault.key" = "/etc/nomos/secrets/vault.key";
    };
  };
}
