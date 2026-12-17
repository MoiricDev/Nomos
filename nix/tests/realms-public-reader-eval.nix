{ nixpkgs }:

let
  lib = nixpkgs.lib;
  module = import ../modules/realms-public-reader.nix;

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

  validOk = evalCfg {
    services.nomos.realmsPublicReader = {
      enable = true;
      package = dummyPkg;
      listenAddress = "127.0.0.1";
      port = 8443;
      publicDatabaseFile = "/var/lib/realms-public/realms-public.sqlite3";
      privateVaultDir = "/var/lib/realms-private";
      extraArgs = [ "--max-connections=64" ];
    };
  };

  validIpv6Ok = evalCfg {
    services.nomos.realmsPublicReader = {
      enable = true;
      package = dummyPkg;
      listenAddress = "::1";
      port = 8443;
      publicDatabaseFile = "/var/lib/realms-public/public.sqlite3";
      privateVaultDir = "/var/lib/realms-private";
    };
  };

  # Hostile publicDatabaseFile paths (/nix/store, /tmp, /var/tmp, /dev/shm, traversal, //, trailing /, newline)
  badPublicDbConfigs = map (
    publicDatabaseFile:
    evalCfg {
      services.nomos.realmsPublicReader = {
        enable = true;
        inherit publicDatabaseFile;
        privateVaultDir = "/var/lib/realms-private";
      };
    }
  ) [
    "/nix/store/0123456789abcdfghijklmnpqrsvwxyz-realms.sqlite3"
    "/tmp/realms-public.sqlite3"
    "/var/tmp/realms-public.sqlite3"
    "/dev/shm/realms-public.sqlite3"
    "/var/lib/../tmp/realms.sqlite3"
    "/var/lib/realms-public/./public.sqlite3"
    "//var/lib/realms-public/public.sqlite3"
    "/var/lib/realms-public/"
    "/var/lib/realms-public/db\nReadWritePaths=/var/lib/realms-private"
  ];

  # Hostile privateVaultDir paths and overlapping vault/public DB paths
  badVaultConfigs = map (
    privateVaultDir:
    evalCfg {
      services.nomos.realmsPublicReader = {
        enable = true;
        publicDatabaseFile = "/var/lib/realms-public/realms-public.sqlite3";
        inherit privateVaultDir;
      };
    }
  ) [
    "/nix/store/0123456789abcdfghijklmnpqrsvwxyz-vault"
    "/tmp/private-vault"
    "/dev/shm/private-vault"
    "/var/lib/../realms-private"
    "/var/lib/realms-public"
    "/var/lib/realms-public/realms-public.sqlite3"
  ];

  # Hostile extraArgs (override/mutation/vault/secret flags and control chars)
  badExtraArgsConfigs = map (
    extraArgs:
    evalCfg {
      services.nomos.realmsPublicReader = {
        enable = true;
        inherit extraArgs;
      };
    }
  ) [
    [ "--exposure=sovereign" ]
    [ "--exposure" "sovereign" ]
    [ "--bearer-token-file=/etc/realms.token" ]
    [ "--public-db=/var/lib/realms-private/private.sqlite3" ]
    [ "--private-vault=/var/lib/realms-private" ]
    [ "--read-write" ]
    [ "--enable-mutations" ]
    [ "--allow-write" ]
    [ "--listen=0.0.0.0:80" ]
    [ "--bind=0.0.0.0:80" ]
    [ "--port=80" ]
    [ "--token=secret" ]
    [ "-w" ]
    [ "--max-connections=64\nExecStart=/bin/sh" ]
  ];

  badListenAddr = evalCfg {
    services.nomos.realmsPublicReader = {
      enable = true;
      listenAddress = "127.0.0.1\nExecStart=/bin/sh";
    };
  };

  svc = validOk.systemd.services.nomos-realms-public-reader;
in
assert failedAssertions validOk == [ ];
assert failedAssertions validIpv6Ok == [ ];
assert builtins.all (c: failedAssertions c != [ ]) badPublicDbConfigs;
assert builtins.all (c: failedAssertions c != [ ]) badVaultConfigs;
assert builtins.all (c: failedAssertions c != [ ]) badExtraArgsConfigs;
assert failedAssertions badListenAddr != [ ];
assert svc.serviceConfig.DynamicUser == true;
assert svc.serviceConfig.ReadOnlyPaths == [ "/var/lib/realms-public/realms-public.sqlite3" ];
assert svc.serviceConfig.InaccessiblePaths == [
  "/var/lib/realms-private"
  "/tmp"
  "/dev/shm"
];
assert svc.serviceConfig.ProtectSystem == "strict";
assert svc.serviceConfig.NoNewPrivileges == true;
assert lib.hasInfix "--exposure public-internet" svc.serviceConfig.ExecStart;
assert lib.hasInfix "--bind 127.0.0.1:8443" svc.serviceConfig.ExecStart;
assert lib.hasInfix "--public-db /var/lib/realms-public/realms-public.sqlite3" svc.serviceConfig.ExecStart;
assert !(lib.hasInfix "serve-public-reader" svc.serviceConfig.ExecStart);
assert !(lib.hasInfix "--read-only" svc.serviceConfig.ExecStart);
assert !(lib.hasInfix "/var/lib/realms-private" svc.serviceConfig.ExecStart);
true
