{
  description = "Nomos reusable pure-IPv6 NixOS modules for Cell, Loom, WireGuard mesh, vTPM secrets, deadman rollback, and binary cache";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  };

  outputs = { self, nixpkgs }: {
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
          wireguard-wg0
          nomos-mesh
          secrets
          deadman-rollback
          nomos-cell
          nomos-loom
          binary-cache
        ];
      };
    };

    devShells = nixpkgs.lib.genAttrs [ "x86_64-linux" "aarch64-linux" ] (system:
      let
        pkgs = nixpkgs.legacyPackages.${system};
      in
      {
        default = pkgs.mkShell {
          packages = with pkgs; [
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
