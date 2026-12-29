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
        inference-dataplane = import ./nix/modules/inference-dataplane.nix;
        nomos-sovereign-seam = import ./nix/modules/nomos-sovereign-seam.nix;
        silicon-governor = import ./nix/modules/silicon-governor.nix;
        acumen-edge-service = import ./nix/modules/acumen-edge-service.nix;
        realms-public-reader = import ./nix/modules/realms-public-reader.nix;
        fabrico11y-cloud-store = import ./nix/modules/fabrico11y-cloud-store.nix;
        archetype-gce-hub = import ./nix/archetypes/gce-hub.nix;
        archetype-edge-gpu-cell = import ./nix/archetypes/edge-gpu-cell.nix;
        archetype-gce-observability-store = import ./nix/archetypes/gce-observability-store.nix;

        default = {
          imports = [
            base-ipv6
            nomos-mesh
            secrets
            deadman-rollback
            nomos-cell
            nomos-loom
            binary-cache
            inference-dataplane
            nomos-sovereign-seam
            silicon-governor
            acumen-edge-service
            realms-public-reader
            fabrico11y-cloud-store
          ];
        };
      };

      nixosConfigurations = {
        demo-hub = nixpkgs.lib.nixosSystem {
          system = "x86_64-linux";
          modules = [
            self.nixosModules.archetype-gce-hub
            {
              networking.hostName = "demo-hub";
              fileSystems."/" = {
                device = "/dev/disk/by-label/nixos";
                fsType = "ext4";
              };
              boot.loader.grub.enable = false;

              services.nomos.archetypes.gceHub = {
                enable = true;
                loomPackage = nomosPackages.nomos-loom;
                nodeName = "demo-hub";
              };

              services.nomos.mesh.peers = [
                {
                  publicKey = "BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB=";
                  allowedIPs = [ "fd4e:6f6d:6f73:1::2/128" ];
                }
              ];

              services.nomos.loom.behindTlsProxy = true;
            }
          ];
        };

        demo-edge = nixpkgs.lib.nixosSystem {
          system = "x86_64-linux";
          modules = [
            self.nixosModules.archetype-edge-gpu-cell
            {
              networking.hostName = "demo-edge";
              fileSystems."/" = {
                device = "/dev/disk/by-label/nixos";
                fsType = "ext4";
              };
              boot.loader.grub.enable = false;

              services.nomos.archetypes.edgeGpuCell = {
                enable = true;
                cellPackage = nomosPackages.nomos-cell;
                enableDriverLabSpecialisation = true;
                enableInferenceDataplane = true;
                enableSiliconGovernor = true;
              };

              services.nomos.mesh = {
                inferenceSlice.enable = true;
                deadmanRollback.probePeerIpv6 = "fd4e:6f6d:6f73::1";
                peers = [
                  {
                    publicKey = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
                    allowedIPs = [ "fd4e:6f6d:6f73::/48" ];
                    endpoint = "[2001:db8:100::1]:51820";
                  }
                ];
              };
            }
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
        gce-observability-store-eval =
          assert import ./nix/tests/gce-observability-store-eval.nix { inherit nixpkgs; };
          pkgs.runCommand "gce-observability-store-eval" { } "touch $out";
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
              nixd
              pkg-config
              rust-analyzer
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
