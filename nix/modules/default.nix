{
  imports = [
    ./base-ipv6.nix
    ./wireguard-wg0.nix
    ./mesh.nix
    ./secrets.nix
    ./deadman-rollback.nix
    ./nomos-cell.nix
    ./nomos-loom.nix
    ./binary-cache.nix
  ];
}
