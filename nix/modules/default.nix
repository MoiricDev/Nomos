{
  imports = [
    ./base-ipv6.nix
    ./mesh.nix
    ./secrets.nix
    ./deadman-rollback.nix
    ./nomos-cell.nix
    ./nomos-loom.nix
    ./binary-cache.nix
    ./inference-dataplane.nix
    ./nomos-sovereign-seam.nix
    ./silicon-governor.nix
    ./acumen-edge-service.nix
    ./nomos-g15-hud.nix
    ./realms-public-reader.nix
  ];
}
