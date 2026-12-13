# Synthetic NixOS edge-cell template consuming Nomos modules.
{ pkgs, ... }:

{
  imports = [
    # In a private fleet flake, import:
    # nomos.nixosModules.default
  ];

  services.nomos.baseIpv6.enable = true;

  services.nomos.secrets.enable = true;

  services.nomos.mesh = {
    enable = true;
    ulaPrefix = "fd4e:6f6d:6f73::/48";
    addresses = [ "fd4e:6f6d:6f73::3/48" ];
    privateKeyFile = "/run/credentials/wg-nomos/private.key";
    deadmanRollback = {
      enable = true;
      graceSeconds = 180;
      probePeerIpv6 = "fd4e:6f6d:6f73::1";
    };
    peers = [
      {
        publicKey = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
        allowedIPs = [ "fd4e:6f6d:6f73::/48" ];
        endpoint = "[2001:db8:100::1]:51820";
        persistentKeepalive = 25;
      }
    ];
  };

  services.nomos.cell = {
    enable = true;
    package = pkgs.nomos-cell;
    canonPath = "/etc/nomos/canon.cbor";
  };

  services.nomos.binaryCache = {
    enable = true;
    substituters = [ "http://[::1]:7441" ];
    trustedPublicKeys = [
      "example-cache-1:DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDD="
    ];
  };
}
