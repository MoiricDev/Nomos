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
      bindAddress = "fd4e:6f6d:6f73:1::1";
      bearerTokenFile = "/run/secrets/acumen-bearer-token";
      idleUnloadSecs = 300;
      extraArgs = [ "--q4" ];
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

  ulaFull8Ok = evalCfg {
    services.nomos.acumenEdge = {
      enable = true;
      package = dummyPkg;
      bindAddress = "fd00:0:0:0:0:0:0:1";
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

  splitLoomNode2Ok = evalCfg {
    services.nomos.acumenEdge = {
      enable = true;
      package = dummyPkg;
      bindAddress = "10.77.0.2";
      bearerTokenFile = "/run/secrets/acumen-bearer-token";
      serviceMode = "ragged-retrieval";
      maxRaggedTokens = 8192;
      vramCapMib = 3584;
    };
  };

  # Hostile bind addresses (wildcard, LAN, public, malformed IPv6 ULA)
  badBindConfigs = map (
    bindAddress:
    evalCfg {
      services.nomos.acumenEdge = {
        enable = true;
        inherit bindAddress;
        bearerTokenFile = "/etc/nomos/acumen.token";
      };
    }
  ) [
    "0.0.0.0"
    "::"
    "192.168.1.10"
    "100.64.0.1"
    "100.127.255.254"
    "8.8.8.8"
    "fd00:1"
    "fd00:123456789::1"
    "fd00:1:2:3:4:5:6:7:8:9"
    "fd00:1:2:3:4:5:6:7::8"
    "fd00::1::2"
    "fd::1"
    "fe80::1"
  ];

  meshNoTokenBad = evalCfg {
    services.nomos.acumenEdge = {
      enable = true;
      bindAddress = "fd4e:6f6d:6f73:1::1";
    };
  };

  # Hostile bearerTokenFile paths (/nix/store, /tmp, /var/tmp, /dev/shm, traversal, //, :, newline)
  badTokenFileConfigs = map (
    bearerTokenFile:
    evalCfg {
      services.nomos.acumenEdge = {
        enable = true;
        bindAddress = "fd4e:6f6d:6f73:1::1";
        inherit bearerTokenFile;
      };
    }
  ) [
    "/nix/store/0123456789abcdfghijklmnpqrsvwxyz-acumen-secret"
    "/tmp/acumen.token"
    "/var/tmp/acumen.token"
    "/dev/shm/acumen.token"
    "//tmp/acumen.token"
    "/var/../tmp/acumen.token"
    "/run/../dev/shm/acumen.token"
    "/run/secrets/./acumen.token"
    "/run/secrets/acumen/"
    "/run/secrets/tok:injected"
    "/run/secrets/tok\nExecStart=/bin/sh"
  ];

  # Hostile nvidiaSmiPath
  badNvidiaSmiPath = evalCfg {
    services.nomos.acumenEdge = {
      enable = true;
      bindAddress = "127.0.0.1";
      nvidiaSmiPath = "/usr/bin/nvidia-smi\nExecStopPost=/bin/sh";
    };
  };

  # Hostile extraArgs (secret flags, credential overrides, bind/port/idle-unload smuggling, newlines)
  badExtraArgsConfigs = map (
    extraArgs:
    evalCfg {
      services.nomos.acumenEdge = {
        enable = true;
        bindAddress = "127.0.0.1";
        inherit extraArgs;
      };
    }
  ) [
    [ "--bearer-token=leaked" ]
    [ "--auth-token=leak" ]
    [ "--auth-token-file=/tmp/leak" ]
    [ "--bearer-token-credential=other" ]
    [ "--token=secret" ]
    [ "--api-key=secret" ]
    [ "--bind" "0.0.0.0:8090" ]
    [ "--bind=0.0.0.0:8090" ]
    [ "--port=9090" ]
    [ "--idle-unload-secs" "0" ]
    [ "--idle-unload-secs=0" ]
    [ "--service-mode=ragged-retrieval" ]
    [ "--max-ragged-tokens=8192" ]
    [ "--vram-cap-mib=3584" ]
    [ "--q4\nExecStart=/bin/sh" ]
  ];

  svc = meshOk.systemd.services.nomos-acumen-edge;
  node2Svc = splitLoomNode2Ok.systemd.services.nomos-acumen-edge;
  stopPost = builtins.readFile (lib.removePrefix "+" svc.serviceConfig.ExecStopPost);
in
assert failedAssertions meshOk == [ ];
assert failedAssertions ulaOk == [ ];
assert failedAssertions ulaFull8Ok == [ ];
assert failedAssertions p2pOk == [ ];
assert failedAssertions loopbackOk == [ ];
assert failedAssertions splitLoomNode2Ok == [ ];
assert lib.hasInfix "--service-mode ragged-retrieval" node2Svc.serviceConfig.ExecStart;
assert lib.hasInfix "--max-ragged-tokens 8192" node2Svc.serviceConfig.ExecStart;
assert lib.hasInfix "--vram-cap-mib 3584" node2Svc.serviceConfig.ExecStart;
assert builtins.all (c: failedAssertions c != [ ]) badBindConfigs;
assert failedAssertions meshNoTokenBad != [ ];
assert builtins.all (c: failedAssertions c != [ ]) badTokenFileConfigs;
assert failedAssertions badNvidiaSmiPath != [ ];
assert builtins.all (c: failedAssertions c != [ ]) badExtraArgsConfigs;
assert svc.environment.CUDA_MODULE_LOADING == "LAZY";
assert svc.environment.MALLOC_ARENA_MAX == "1";
assert svc.serviceConfig.LoadCredential == [ "acumen_bearer_token:/run/secrets/acumen-bearer-token" ];
assert lib.hasInfix "--idle-unload-secs 300" svc.serviceConfig.ExecStart;
assert lib.hasInfix "--bearer-token-credential acumen_bearer_token" svc.serviceConfig.ExecStart;
assert !(lib.hasInfix "/run/secrets/acumen-bearer-token" svc.serviceConfig.ExecStart);
assert lib.hasInfix "-rgc" stopPost;
assert lib.hasInfix "balance_performance" stopPost;
true
