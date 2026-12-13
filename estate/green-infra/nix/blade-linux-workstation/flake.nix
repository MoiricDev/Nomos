{
  description = "blade-linux-workstation — Declarative Fedora 45 workstation config, Home Manager, Rust blade-ctl verifier & cloud-offload FSM spec";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";
    home-manager = {
      url = "github:nix-community/home-manager/release-26.11";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { self, nixpkgs, home-manager }:
    let
      system = "x86_64-linux";
      pkgs = import nixpkgs { inherit system; };
      systemBundle = import ./system { inherit pkgs; };

      # Zero-dependency std-only Rust binary (edition 2024; clean on both nixpkgs rustc 1.99.1 and host rustc 1.100.1)
      bladeCtl = pkgs.runCommandCC "blade-ctl" {
        nativeBuildInputs = [ pkgs.rustc ];
      } ''
        mkdir -p "$out/bin"
        rustc --edition 2024 -D warnings \
          -C opt-level=z -C lto=yes -C codegen-units=1 -C strip=symbols \
          --crate-name blade_ctl \
          ${./tools/blade-ctl/src}/main.rs \
          -o "$out/bin/blade-ctl"
      '';

      offloadPort = pkgs.runCommandCC "offload-port" {
        nativeBuildInputs = [ pkgs.rustc ];
      } ''
        mkdir -p "$out/bin"
        rustc --edition 2024 -D warnings \
          -C opt-level=z -C lto=yes -C codegen-units=1 -C strip=symbols \
          --crate-name offload_port \
          ${./tools/offload-port/src}/main.rs \
          -o "$out/bin/offload-port"
      '';

      verifyDrift = pkgs.writeShellApplication {
        name = "blade-verify-drift";
        text = ''
          exec ${bladeCtl}/bin/blade-ctl verify "$@"
        '';
      };

      applySystem = pkgs.writeShellApplication {
        name = "blade-apply-system";
        text = ''
          if [ "''${1:-}" = "--apply" ]; then
            shift
            exec ${bladeCtl}/bin/blade-ctl apply --bundle "${systemBundle}" "$@"
          else
            exec ${bladeCtl}/bin/blade-ctl diff --bundle "${systemBundle}" "$@"
          fi
        '';
      };

      switchHome = pkgs.writeShellApplication {
        name = "blade-switch-home";
        runtimeInputs = [ pkgs.nix home-manager.packages.${system}.default ];
        text = ''
          exec home-manager switch -b hm-backup --flake "path:${self}#blade" "$@"
        '';
      };

      bladeHome = home-manager.lib.homeManagerConfiguration {
        inherit pkgs;
        modules = [ ./home ];
      };
    in
    {
      homeConfigurations = {
        "kmosoti@fedora-blade" = bladeHome;
        blade = bladeHome;
      };

      packages.${system} = {
        system-bundle = systemBundle;
        blade-ctl = bladeCtl;
        offload-port = offloadPort;
        verify-drift = verifyDrift;
        apply-system = applySystem;
        switch-home = switchHome;
        default = bladeCtl;
      };

      apps.${system} = {
        verify-drift = {
          type = "app";
          program = "${verifyDrift}/bin/blade-verify-drift";
          meta.description = "Read-only drift audit comparing live fedora-blade kernel/daemon state to declared spec";
        };
        apply-system = {
          type = "app";
          program = "${applySystem}/bin/blade-apply-system";
          meta.description = "Diff or apply online Nix-built fedora-blade system drop-ins (zero reboot, zero daemon restart)";
        };
        switch-home = {
          type = "app";
          program = "${switchHome}/bin/blade-switch-home";
          meta.description = "Hermetic Home Manager switch with pkgs.nix on PATH (provides nix-env on Fedora RPM Nix)";
        };
        offload-port = {
          type = "app";
          program = "${offloadPort}/bin/offload-port";
          meta.description = "Versioned GCP Spot offload FSM, budget gate, and drift auditor";
        };
      };

      checks.${system} = {
        manifest-valid = pkgs.runCommand "check-blade-manifest" {
          nativeBuildInputs = [ pkgs.jq ];
        } ''
          jq -e '.schemaVersion == 2 and .host == "fedora-blade" and .online.sysctl."vm.swappiness" == "180" and .online.sysctl."net.ipv4.tcp_rmem" == "4096 131072 16777216"' \
            "${systemBundle}/share/blade-linux-workstation/manifest.json" > /dev/null
          touch "$out"
        '';

        # Enforces Single Source of Truth: Nix system/*.nix <-> Rust tools/blade-ctl/src/spec.rs
        spec-parity = pkgs.runCommand "check-blade-spec-parity" {
          nativeBuildInputs = [ pkgs.diffutils ];
        } ''
          diff -u \
            "${systemBundle}/share/blade-linux-workstation/generated_spec.rs" \
            "${./tools/blade-ctl/src/spec.rs}"
          touch "$out"
        '';

        blade-ctl-tests = pkgs.runCommandCC "check-blade-ctl-tests" {
          nativeBuildInputs = [ pkgs.rustc ];
        } ''
          rustc --edition 2024 --test -D warnings \
            --crate-name blade_ctl_tests \
            ${./tools/blade-ctl/src}/main.rs \
            -o "$TMPDIR/blade-ctl-tests"
          "$TMPDIR/blade-ctl-tests"
          touch "$out"
        '';

        blade-ctl-clippy = pkgs.runCommandCC "check-blade-ctl-clippy" {
          nativeBuildInputs = [ pkgs.rustc pkgs.clippy ];
        } ''
          clippy-driver --edition 2024 -D warnings \
            --crate-name blade_ctl \
            ${./tools/blade-ctl/src}/main.rs \
            -o "$TMPDIR/blade-ctl-clippy"
          clippy-driver --edition 2024 --test -D warnings \
            --crate-name blade_ctl_tests \
            ${./tools/blade-ctl/src}/main.rs \
            -o "$TMPDIR/blade-ctl-clippy-tests"
          touch "$out"
        '';

        blade-ctl-builds = pkgs.runCommand "check-blade-ctl-exec" { } ''
          test -x "${bladeCtl}/bin/blade-ctl"
          touch "$out"
        '';

        offload-port-tests = pkgs.runCommandCC "check-offload-port-tests" {
          nativeBuildInputs = [ pkgs.rustc pkgs.sqlite ];
        } ''
          rustc --edition 2024 --test -D warnings \
            --crate-name offload_port_tests \
            ${./tools/offload-port/src}/main.rs \
            -o "$TMPDIR/offload-port-tests"
          "$TMPDIR/offload-port-tests"
          touch "$out"
        '';

        offload-port-clippy = pkgs.runCommandCC "check-offload-port-clippy" {
          nativeBuildInputs = [ pkgs.rustc pkgs.clippy ];
        } ''
          clippy-driver --edition 2024 -D warnings \
            --crate-name offload_port \
            ${./tools/offload-port/src}/main.rs \
            -o "$TMPDIR/offload-port-clippy"
          clippy-driver --edition 2024 --test -D warnings \
            --crate-name offload_port_tests \
            ${./tools/offload-port/src}/main.rs \
            -o "$TMPDIR/offload-port-clippy-tests"
          touch "$out"
        '';

        offload-port-builds = pkgs.runCommand "check-offload-port-exec" { } ''
          test -x "${offloadPort}/bin/offload-port"
          touch "$out"
        '';
      };
    };
}
