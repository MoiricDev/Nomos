{ pkgs }:

let
  hubPrivateKey = "+OpEawYlI3qqNx4O8WcQ0Rn0FoYRR0aGduGmc9RsTU4=";
  hubPublicKey = "ijdA5KdYEppWABe6kPRqsmh8i0RwNyIpGWJhGxVAx0o=";
  edgePrivateKey = "2FxYvjaCkAMVGI9oexk7iHHGPGKyiqUO7D3b3WoWCm0=";
  edgePublicKey = "tmdY4k42jdYVMCyFWZ+0UQehn9B79mpZk2eNGFqzFXQ=";
in
pkgs.testers.runNixOSTest {
  name = "nomos-mesh-two-node";

  nodes = {
    hub = {
      imports = [
        ../modules/mesh.nix
        ../modules/deadman-rollback.nix
      ];

      virtualisation.vlans = [ 1 ];
      networking.useDHCP = false;
      networking.interfaces.eth1.ipv6.addresses = [
        {
          address = "2001:db8::1";
          prefixLength = 64;
        }
      ];

      environment.etc."wg-nomos.key" = {
        text = hubPrivateKey;
        mode = "0400";
      };

      services.nomos.mesh = {
        enable = true;
        addresses = [ "fd4e:6f6d:6f73::1/48" ];
        privateKeyFile = "/etc/wg-nomos.key";
        deadmanRollback.enable = false;
        peers = [
          {
            publicKey = edgePublicKey;
            allowedIPs = [ "fd4e:6f6d:6f73::2/128" ];
            endpoint = "[2001:db8::2]:51820";
          }
        ];
      };
    };

    edge = {
      imports = [
        ../modules/mesh.nix
        ../modules/deadman-rollback.nix
      ];

      virtualisation.vlans = [ 1 ];
      networking.useDHCP = false;
      networking.interfaces.eth1.ipv6.addresses = [
        {
          address = "2001:db8::2";
          prefixLength = 64;
        }
      ];

      environment.etc."wg-nomos.key" = {
        text = edgePrivateKey;
        mode = "0400";
      };

      services.nomos.mesh = {
        enable = true;
        addresses = [ "fd4e:6f6d:6f73::2/48" ];
        privateKeyFile = "/etc/wg-nomos.key";
        deadmanRollback.enable = false;
        peers = [
          {
            publicKey = hubPublicKey;
            allowedIPs = [ "fd4e:6f6d:6f73::1/128" ];
            endpoint = "[2001:db8::1]:51820";
          }
        ];
      };
    };
  };

  testScript = ''
    start_all()

    hub.wait_for_unit("wireguard-wg-nomos.service")
    edge.wait_for_unit("wireguard-wg-nomos.service")
    hub.wait_for_unit("nftables.service")
    edge.wait_for_unit("nftables.service")

    hub.succeed("ip -6 addr show dev wg-nomos | grep -q 'fd4e:6f6d:6f73::1/48'")
    edge.succeed("ip -6 addr show dev wg-nomos | grep -q 'fd4e:6f6d:6f73::2/48'")

    hub.succeed("nft list table inet nomos-mesh | grep -q 'drop'")
    edge.succeed("nft list table inet nomos-mesh | grep -q 'drop'")

    hub.succeed("ping -6 -c 3 fd4e:6f6d:6f73::2")
    edge.succeed("ping -6 -c 3 fd4e:6f6d:6f73::1")
  '';
}
