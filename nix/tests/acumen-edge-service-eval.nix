{ nixpkgs }:

let
  lib = nixpkgs.lib;
  module = import ../modules/acumen-edge-service.nix;

  evalCfg =
    extra:
    (lib.nixosSystem {
      system = "x86_64-linux";
      modules = [
        module
        {
          system.stateVersion = "26.11";
          fileSystems."/" = {
            device = "/dev/disk/by-label/nixos";
            fsType = "ext4";
          };
          boot.loader.grub.enable = false;
        }
        extra
      ];
    }).config;

  failedAssertions = cfg: builtins.filter (a: !a.assertion) cfg.assertions;

  dummyPkg = nixpkgs.legacyPackages.x86_64-linux.hello;

  meshOk = evalCfg {
    services.nomos.acumenEdge = {
      enable = true;
      package = dummyPkg;
      bindAddress = "100.64.0.1";
      bearerTokenFile = "/run/secrets/acumen-bearer-token";
      idleUnloadSecs = 300;
    };
  };

  ulaOk = evalCfg {
    services.nomos.acumenEdge = {
      enable = true;
      package = dummyPkg;
      bindAddress = "fd4e:6f6d:6f73:1::2";
      bearerTokenFile = "/etc/nomos/acumen.token";
      idleUnloadSecs = 60;
    };
  };

  p2pOk = evalCfg {
    services.nomos.acumenEdge = {
      enable = true;
      package = dummyPkg;
      bindAddress = "10.77.0.2";
      bearerTokenFile = "/etc/nomos/acumen.token";
      idleUnloadSecs = 3600;
    };
  };

  loopbackOk = evalCfg {
    services.nomos.acumenEdge = {
      enable = true;
      package = dummyPkg;
      bindAddress = "::1";
      idleUnloadSecs = 30;
    };
  };

  wildcardV4Bad = evalCfg {
    services.nomos.acumenEdge = {
      enable = true;
      bindAddress = "0.0.0.0";
      bearerTokenFile = "/etc/nomos/acumen.token";
    };
  };

  wildcardV6Bad = evalCfg {
    services.nomos.acumenEdge = {
      enable = true;
      bindAddress = "::";
      bearerTokenFile = "/etc/nomos/acumen.token";
    };
  };

  lanBad = evalCfg {
    services.nomos.acumenEdge = {
      enable = true;
      bindAddress = "192.168.1.10";
      bearerTokenFile = "/etc/nomos/acumen.token";
    };
  };

  publicBad = evalCfg {
    services.nomos.acumenEdge = {
      enable = true;
      bindAddress = "8.8.8.8";
      bearerTokenFile = "/etc/nomos/acumen.token";
    };
  };

  meshNoTokenBad = evalCfg {
    services.nomos.acumenEdge = {
      enable = true;
      bindAddress = "100.64.0.1";
    };
  };

  tmpTokenBad = evalCfg {
    services.nomos.acumenEdge = {
      enable = true;
      bindAddress = "100.64.0.1";
      bearerTokenFile = "/tmp/acumen.token";
    };
  };

  argvTokenBad = evalCfg {
    services.nomos.acumenEdge = {
      enable = true;
      bindAddress = "127.0.0.1";
      extraArgs = [ "--bearer-token=leaked" ];
    };
  };

  svc = meshOk.systemd.services.nomos-acumen-edge;
  stopPost = builtins.readFile (lib.removePrefix "+" svc.serviceConfig.ExecStopPost);
in
assert failedAssertions meshOk == [ ];
assert failedAssertions ulaOk == [ ];
assert failedAssertions p2pOk == [ ];
assert failedAssertions loopbackOk == [ ];
assert failedAssertions wildcardV4Bad != [ ];
assert failedAssertions wildcardV6Bad != [ ];
assert failedAssertions lanBad != [ ];
assert failedAssertions publicBad != [ ];
assert failedAssertions meshNoTokenBad != [ ];
assert failedAssertions tmpTokenBad != [ ];
assert failedAssertions argvTokenBad != [ ];
assert svc.environment.CUDA_MODULE_LOADING == "LAZY";
assert svc.environment.MALLOC_ARENA_MAX == "1";
assert svc.serviceConfig.LoadCredential == [ "acumen_bearer_token:/run/secrets/acumen-bearer-token" ];
assert lib.hasInfix "--idle-unload-secs 300" svc.serviceConfig.ExecStart;
assert lib.hasInfix "--bearer-token-credential acumen_bearer_token" svc.serviceConfig.ExecStart;
assert !(lib.hasInfix "/run/secrets/acumen-bearer-token" svc.serviceConfig.ExecStart);
assert lib.hasInfix "-rgc" stopPost;
assert lib.hasInfix "balance_performance" stopPost;
true
