{ nixpkgs }:

let
  lib = nixpkgs.lib;

  evalCfg =
    module: extra:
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
          users.users.operator.isNormalUser = true;
        }
        extra
      ];
    }).config;

  failedAssertions = cfg: builtins.filter (a: !a.assertion) cfg.assertions;

  # Stands in for FabricO11y, whose command is called fabric.
  package = nixpkgs.legacyPackages.x86_64-linux.writeShellScriptBin "fabric" "true";

  hud = extra: evalCfg ../modules/nomos-g15-hud.nix {
    services.nomos.g15Hud = {
      enable = true;
      user = "operator";
      inherit package;
    } // extra;
  };

  default = hud { };
  larger = hud { fontSize = 16; };

  archetype = enableG15Hud: evalCfg ../archetypes/edge-gpu-cell.nix {
    services.nomos.archetypes.edgeGpuCell = {
      enable = true;
      inherit enableG15Hud;
    };
    services.nomos.g15Hud = { inherit package; user = "operator"; };
  };

  tty1 = cfg: cfg.systemd.services."kmsconvt@tty1".serviceConfig;
  command = lib.last (tty1 default).ExecStart;
  # Reading the script builds it, which also proves that it is valid shell.
  scriptOf = cfg: builtins.readFile (lib.last (lib.splitString " -- " (lib.last (tty1 cfg).ExecStart)));
  script = scriptOf default;

  rejected = [
    { user = null; }
    { user = "root"; }
    { user = "nobody-declared"; }
    { package = null; }
    { dataDir = "/tmp/collector"; }
    { dataDir = "/dev/shm/collector"; }
    { dataDir = "/var/lib/../../tmp/collector"; }
    { dataDir = "relative/collector"; }
  ];
in
assert failedAssertions default == [ ];
assert failedAssertions larger == [ ];
assert builtins.all (extra: failedAssertions (hud extra) != [ ]) rejected;
assert !(builtins.tryEval (hud { fontSize = 4; }).services.kmscon.config.font-size).success;
assert !(builtins.tryEval (scriptOf (hud { view = "other"; }))).success;

# tty1 runs the deck as its only process, sized by the terminal.
assert lib.hasInfix "--vt=%I" command;
assert lib.hasInfix "--login" command;
assert lib.hasInfix "\nexec " script;
assert lib.hasInfix "/bin/fabric --data-dir /var/lib/fabrico11y/collector flight-deck --interactive" script;
assert lib.hasInfix "/collector tui --interactive" (scriptOf (hud { view = "planet"; }));
assert !(lib.hasInfix "--cols" script) && !(lib.hasInfix "--rows" script);
assert !(lib.hasInfix "--demo" script);
assert builtins.elem "kmsconvt@tty1.service" default.systemd.targets.getty.wants;

# Least privilege: one account, three groups, no capability, no write access.
assert lib.hasInfix "--reuid=operator" script;
assert lib.hasInfix "--groups=users,video,inference" script;
assert lib.hasInfix "--bounding-set=-all" script;
assert lib.hasInfix "--no-new-privs" script;
assert (tty1 default).ReadOnlyPaths == [ "-/var/lib/fabrico11y/collector" ];
assert default.users.groups ? inference;
assert lib.hasInfix "chgrp inference /sys%p/energy_uj" default.services.udev.extraRules;
assert !(lib.hasInfix "/tmp" script) && !(lib.hasInfix "/dev/shm" script);

assert default.services.kmscon.config.font-size == 14;
assert larger.services.kmscon.config.font-size == 16;
assert default.services.kmscon.config.palette-background == "9, 11, 15";

assert failedAssertions (archetype true) == [ ];
assert (archetype true).services.nomos.g15Hud.enable;
assert !(archetype false).services.nomos.g15Hud.enable;
true
