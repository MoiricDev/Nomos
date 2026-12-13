# Synthetic NixOS 26.11 mesh hub template consuming the gce-hub archetype.
# Wire `nomos-loom` via `pkgs` from your pinned flake input.
{ pkgs, ... }:

{
  imports = [
    # In a private fleet flake, import:
    # nomos.nixosModules.archetype-gce-hub
  ];

  services.nomos.archetypes.gceHub = {
    enable = true;
    ulaAddress = "fd4e:6f6d:6f73::1";
    loomPackage = pkgs.nomos-loom;
    nodeName = "demo-hub";
  };

  services.nomos.mesh.peers = [
    {
      publicKey = "BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB=";
      allowedIPs = [ "fd4e:6f6d:6f73:1::2/128" ];
    }
    {
      publicKey = "CCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCC=";
      allowedIPs = [ "fd4e:6f6d:6f73:1::3/128" ];
    }
  ];

  services.nomos.loom = {
    behindTlsProxy = true;
    credentials = {
      "vault.key" = "/etc/nomos/secrets/vault.key";
    };
  };
}
