{
  description = "Nomos pure-IPv6 host-state convergence packages, NixOS modules, and VM checks";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";
  };

  outputs = { self, nixpkgs }:
    let
      pkgs = nixpkgs.legacyPackages.x86_64-linux;
      nomosPackages = import ./nix/lib/build-nomos.nix { inherit pkgs; };
    in
    {
      nixosModules = rec {
        base-ipv6 = import ./nix/modules/base-ipv6.nix;
        wireguard-wg0 = import ./nix/modules/wireguard-wg0.nix;
        nomos-mesh = import ./nix/modules/mesh.nix;
        secrets = import ./nix/modules/secrets.nix;
        deadman-rollback = import ./nix/modules/deadman-rollback.nix;
        nomos-cell = import ./nix/modules/nomos-cell.nix;
        nomos-loom = import ./nix/modules/nomos-loom.nix;
        binary-cache = import ./nix/modules/binary-cache.nix;

        default = {
          imports = [
            base-ipv6
            nomos-mesh
            secrets
            deadman-rollback
            nomos-cell
            nomos-loom
            binary-cache
          ];
        };
      };

      packages.x86_64-linux = nomosPackages // {
        default = pkgs.symlinkJoin {
          name = "nomos";
          paths = builtins.attrValues nomosPackages;
        };
      };

      checks.x86_64-linux = {
        mesh-two-node = import ./nix/tests/mesh-two-node.nix { inherit pkgs; };
        generation-rollback = import ./nix/tests/generation-rollback.nix { inherit pkgs; };
      };

      devShells = nixpkgs.lib.genAttrs [ "x86_64-linux" "aarch64-linux" ] (system:
        let
          shellPkgs = nixpkgs.legacyPackages.${system};
        in
        {
          default = shellPkgs.mkShell {
            packages = with shellPkgs; [
              age
              cargo-mutants
              jujutsu
              markdownlint-cli2
              pkg-config
              sccache
              sqlite
              systemd
              vale
              wireguard-tools
            ];
          };
        });
    };
}
