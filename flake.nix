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
        nomos-g15-hud = import ./nix/modules/nomos-g15-hud.nix;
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
            nomos-g15-hud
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

        nomos-fabrico11y-01 = nixpkgs.lib.nixosSystem {
          system = "x86_64-linux";
          modules = [
            "${nixpkgs}/nixos/modules/virtualisation/google-compute-image.nix"
            self.nixosModules.archetype-gce-observability-store
            {
              networking.hostName = "nomos-fabrico11y-01";
              networking.extraHosts = "fd20:ce::254 metadata.google.internal metadata\n";
              networking.useDHCP = nixpkgs.lib.mkDefault true;
              virtualisation.googleComputeImage.efi = true;
              boot.initrd.availableKernelModules = [
                "gve"
                "gvnic"
                "nvme"
                "sd_mod"
                "virtio_pci"
                "virtio_scsi"
                "virtio_net"
              ];
              boot.kernelModules = [ "gve" ];

              services.nomos.archetypes.gceObservabilityStore = {
                enable = true;
                readerCredentialFile = "/var/lib/fabrico11y/credentials/fabric-reader.token";
                enableSpindleSelf = true;
                enableGcsSnapshotBackup = true;
                gcsSnapshotDestination = "gs://moiric-offload-cache/fabrico11y-backups";
                enrolledOrigins = [
                  {
                    originId = "spindle-d8af92882f7b0658c994d6f20a08f2bc";
                    credentialFile = "/var/lib/fabrico11y/credentials/blade.token";
                  }
                  {
                    originId = "spindle-24aa5d6d19236cbfccb52c00df338c9c";
                    credentialFile = "/var/lib/fabrico11y/credentials/blade-host.token";
                  }
                  {
                    originId = "spindle-f9304ac820ad672c3cb971420d6e9559";
                    credentialFile = "/var/lib/fabrico11y/credentials/g15-01.token";
                  }
                  {
                    originId = "spindle-300397a7d3844d3a21f5f2ebbab60faf";
                    credentialFile = "/var/lib/fabrico11y/credentials/colab-moirai.token";
                  }
                  {
                    originId = "spindle-eccbdb2bc168da65a4869a70b66da807";
                    credentialFile = "/var/lib/fabrico11y/credentials/gcp-spot.token";
                  }
                  {
                    originId = "spindle-1978a7c8f1ca05bdb54e72fc7ed0e859";
                    credentialFile = "/var/lib/fabrico11y/credentials/do-01.token";
                  }
                  {
                    originId = "spindle-12e9140d3ee3649628a1b203a5a08a53";
                    credentialFile = "/var/lib/fabrico11y/credentials/do-02.token";
                  }
                  {
                    originId = "spindle-3ef3536eaa71fc67e2c06e316533a174";
                    credentialFile = "/var/lib/fabrico11y/credentials/cloud-self-telemetry.token";
                  }
                ];
              };

              services.nomos.fabrico11yCloudStore = {
                executablePath = "/var/lib/fabrico11y/bin/fabric-server";
                spindleSelf.executablePath = "/var/lib/fabrico11y/bin/spindle";
              };

              # Allow GCE IPV6_ONLY VPC SSH + high-concurrency local tunnel ingress on eth0 port 22.
              services.nomos.mesh.enable = false;
              services.nomos.ipv6.allowedTcpPorts = [ 22 ];
              services.openssh.listenAddresses = nixpkgs.lib.mkForce [ ];
              services.openssh.settings.PermitRootLogin = "no";
              services.openssh.settings.MaxSessions = 64;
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
        acumen-edge-service-eval =
          assert import ./nix/tests/acumen-edge-service-eval.nix { inherit nixpkgs; };
          pkgs.runCommand "acumen-edge-service-eval" { } "touch $out";
        sovereign-seam-eval =
          assert import ./nix/tests/sovereign-seam-eval.nix { inherit nixpkgs; };
          pkgs.runCommand "sovereign-seam-eval" { } "touch $out";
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
