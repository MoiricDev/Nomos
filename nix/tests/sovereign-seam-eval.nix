{ nixpkgs }:

let
  lib = nixpkgs.lib;
  module = import ../modules/nomos-sovereign-seam.nix;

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

  seamOk = evalCfg {
    services.nomos.sovereignSeam = {
      enable = true;
      spindle.package = dummyPkg;
      acumen.package = dummyPkg;
      hexcore = {
        package = dummyPkg;
        socketPath = "/run/hexcore/daemon.sock";
      };
      milieu = {
        package = dummyPkg;
        bindAddress = "127.0.0.1";
        port = 7420;
        controlSocketPath = "/run/milieu/gateway.sock";
        allowHosts = [
          "blade.nomos.internal"
          "milieu.stage.mosoti.dev"
        ];
        publicOrigin = "https://milieu.stage.mosoti.dev";
      };
    };
  };

  seamIpv6Ok = evalCfg {
    services.nomos.sovereignSeam = {
      enable = true;
      hexcore.package = dummyPkg;
      milieu = {
        package = dummyPkg;
        bindAddress = "::1";
        port = 7420;
        publicOrigin = "https://blade.mesh.mosoti.dev";
      };
    };
  };

  badBindConfigs = map (
    bindAddress:
    evalCfg {
      services.nomos.sovereignSeam = {
        enable = true;
        milieu = {
          package = dummyPkg;
          inherit bindAddress;
        };
      };
    }
  ) [
    "0.0.0.0"
    "::"
    "100.64.0.1"
    "fd4e:6f6d:6f73::1"
    "192.168.1.10"
  ];

  badSocketConfigs = [
    (evalCfg {
      services.nomos.sovereignSeam = {
        enable = true;
        hexcore.socketPath = "/tmp/hexcore.sock";
      };
    })
    (evalCfg {
      services.nomos.sovereignSeam = {
        enable = true;
        milieu.controlSocketPath = "/dev/shm/milieu.sock";
      };
    })
  ];

  badTailscaleConfigs = [
    (evalCfg {
      services.nomos.sovereignSeam = {
        enable = true;
        milieu.allowHosts = [ "blade.tail1234.ts.net" ];
      };
    })
    (evalCfg {
      services.nomos.sovereignSeam = {
        enable = true;
        milieu.publicOrigin = "https://blade.tail1234.ts.net";
      };
    })
  ];

  hxSvc = seamOk.systemd.services.nomos-hexcore;
  mlSvc = seamOk.systemd.services.nomos-milieu-gateway;
  mlV6Svc = seamIpv6Ok.systemd.services.nomos-milieu-gateway;
in
assert failedAssertions seamOk == [ ];
assert failedAssertions seamIpv6Ok == [ ];
assert builtins.all (c: failedAssertions c != [ ]) badBindConfigs;
assert builtins.all (c: failedAssertions c != [ ]) badSocketConfigs;
assert builtins.all (c: failedAssertions c != [ ]) badTailscaleConfigs;
assert lib.hasInfix "daemon --socket /run/hexcore/daemon.sock" hxSvc.serviceConfig.ExecStart;
assert mlSvc.after == [ "nomos-spindle.service" "nomos-hexcore.service" ];
assert mlSvc.requires == [ "nomos-hexcore.service" ];
assert lib.hasInfix "gateway --bind 127.0.0.1:7420 --socket /run/hexcore/daemon.sock --control-socket /run/milieu/gateway.sock --spindle-socket /run/spindle/spindle.sock" mlSvc.serviceConfig.ExecStart;
assert lib.hasInfix "--allow-host blade.nomos.internal" mlSvc.serviceConfig.ExecStart;
assert lib.hasInfix "--public-origin https://milieu.stage.mosoti.dev" mlSvc.serviceConfig.ExecStart;
assert lib.hasInfix "gateway --bind '[::1]:7420'" mlV6Svc.serviceConfig.ExecStart;
true
