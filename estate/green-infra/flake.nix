{
  description = "green-infra — Thin personal moiric stitcher composing Nomos, FabricO11y, Hephaestus, Metron & Jacquard";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-24.11";
    nomos = {
      url = "github:kmosoti/Nomos/ebdb9920fb64a669847d35453e216f98a5c20c42";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    fabrico11y.url = "github:kmosoti/FabricO11y/5b3638fc79168068ef7e25f23e8321a0e079da64";
    hephaestus = {
      url = "github:kmosoti/Hephaestus/58fc357a06ebf9349999b44296f73b2ad3d4306a";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    metron = {
      url = "github:kmosoti/Metron/d138627cee7a335be3ad8cd62c6d787a303b1d24";
      flake = false;
    };
    jacquard = {
      url = "github:kmosoti/Jacquard/dbd5c8b71507e896de122d43aed249c1f07f7859";
      flake = false;
    };
  };

  outputs = { self, nixpkgs, nomos, fabrico11y, hephaestus, metron, jacquard }:
    let
      system = "x86_64-linux";
      mkNode = nodeModule:
        nixpkgs.lib.nixosSystem {
          inherit system;
          modules = [
            fabrico11y.nixosModules.fabrico11y
            ./nix/modules/base-ipv6.nix
            ./nix/modules/wireguard-wg0.nix
            ./nix/modules/secrets.nix
            ./nix/modules/deadman-rollback.nix
            ./nix/modules/fabrico11y.nix
            nodeModule
          ];
        };
    in
    {
      nixosConfigurations = {
        node-ctrl = mkNode ./nix/nodes/ctrl.nix;
        node-vcs = mkNode ./nix/nodes/vcs.nix;
        node-observability = mkNode ./nix/nodes/observability.nix;
      };

      upstreamPlatform = {
        nomos = {
          rev = nomos.rev or "dirty";
          nixosModules = builtins.attrNames nomos.nixosModules;
        };
        fabrico11y = {
          rev = fabrico11y.rev or "dirty";
          nixosModules = builtins.attrNames fabrico11y.nixosModules;
        };
        hephaestus = {
          rev = hephaestus.rev or "dirty";
          packages = builtins.attrNames hephaestus.packages.${system};
        };
        metron = {
          rev = metron.rev or "dirty";
          flake = false;
        };
        jacquard = {
          rev = jacquard.rev or "dirty";
          flake = false;
        };
      };

      clusterMeta = {
        project = "moiric";
        zone = "us-central1-a";
        wgSubnet = "fd10:100::/64";
        wgMtuBytes = 1360;
        nodes = {
          node-ctrl = { wgIp = "fd10:100::1"; machineType = "e2-small"; externalIpv6 = true; allowLlmSecrets = true; };
          node-vcs = { wgIp = "fd10:100::2"; machineType = "e2-micro"; externalIpv6 = false; allowLlmSecrets = false; };
          node-observability = { wgIp = "fd10:100::4"; machineType = "e2-small"; externalIpv6 = false; allowLlmSecrets = false; };
          node-cockpit = { wgIp = "fd10:100::20"; machineType = "ephemeral-laptop"; externalIpv6 = false; allowLlmSecrets = false; };
        };
      };
    };
}
