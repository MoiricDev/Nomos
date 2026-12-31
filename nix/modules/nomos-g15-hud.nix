{ config, lib, pkgs, ... }:

let
  cfg = config.services.nomos.g15Hud;

  viewCommand = {
    flight-deck = "flight-deck";
    planet = "tui";
  }.${cfg.view};

  sessionGroups = [ "users" "video" "inference" ];

  isCleanDurablePath =
    path:
    builtins.match "/[a-zA-Z0-9/_.-]+" path != null
    && !(lib.hasInfix "/../" "${path}/")
    && !(lib.any (root: path == root || lib.hasPrefix "${root}/" path) [ "/tmp" "/dev/shm" ]);

  # kmscon needs root for the display. The deck does not, so the session drops
  # every privilege before it starts and stays the only process on the tty.
  session = pkgs.writeShellScript "nomos-g15-hud-session" ''
    exec ${pkgs.util-linux}/bin/setpriv \
      --reuid=${lib.escapeShellArg cfg.user} \
      --regid=users \
      --groups=${lib.concatStringsSep "," sessionGroups} \
      --bounding-set=-all \
      --inh-caps=-all \
      --no-new-privs \
      ${pkgs.coreutils}/bin/env -i \
      TERM="$TERM" \
      PATH=/run/current-system/sw/bin \
      ${lib.getExe' cfg.package "fabric"} --data-dir ${lib.escapeShellArg cfg.dataDir} ${viewCommand} --interactive
  '';

  # Keep the flags nixpkgs starts every kmscon terminal with. Only the program
  # after "--" differs on tty1.
  kmsconCommand = lib.head (
    lib.splitString " -- " (lib.last config.systemd.services."kmsconvt@".serviceConfig.ExecStart)
  );
in
{
  options.services.nomos.g15Hud = {
    enable = lib.mkEnableOption "the live FabricO11y flight deck on tty1";

    package = lib.mkOption {
      type = lib.types.nullOr lib.types.package;
      default = null;
      description = "Package providing the FabricO11y fabric command.";
    };

    user = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = null;
      example = "operator";
      description = ''
        Existing account that runs the deck. It must be the account that runs the
        FabricO11y collector, because the collector keeps its state readable by
        its owner only. The deck still gets no write access to that state.
      '';
    };

    dataDir = lib.mkOption {
      type = lib.types.str;
      default = "/var/lib/fabrico11y/collector";
      description = "Collector data directory. It is mounted read-only for the deck.";
    };

    view = lib.mkOption {
      type = lib.types.enum [ "flight-deck" "planet" ];
      default = "flight-deck";
      description = "Screen to open: the appliance flight deck, or the planet home view of fabric tui.";
    };

    fontSize = lib.mkOption {
      type = lib.types.ints.between 8 32;
      default = 14;
      description = "kmscon font size in points. The deck adapts to the resulting grid, down to 80x24.";
    };
  };

  config = lib.mkIf cfg.enable {
    assertions = [
      {
        assertion = cfg.package != null;
        message = "services.nomos.g15Hud.package must provide the fabric command.";
      }
      {
        assertion = cfg.user != null && cfg.user != "root" && config.users.users ? ${cfg.user};
        message = "services.nomos.g15Hud.user must name the existing, non-root account that runs the FabricO11y collector.";
      }
      {
        assertion = isCleanDurablePath cfg.dataDir;
        message = "services.nomos.g15Hud.dataDir (${cfg.dataDir}) must be a clean absolute path outside /tmp and /dev/shm.";
      }
    ];

    users.groups.inference = { };

    services.kmscon = {
      enable = true;
      config = {
        font-size = cfg.fontSize;
        # The deck leaves the background to the terminal: kmscon does not fill
        # the full row height, so painted areas come out striped.
        palette = lib.mkDefault "custom";
        palette-background = lib.mkDefault "9, 11, 15";
        palette-foreground = lib.mkDefault "224, 222, 218";
      };
    };

    # CPU package energy is readable by root only (CVE-2020-8694). The deck needs
    # it for its power reading, so the inference group may read it too.
    services.udev.extraRules = ''
      ACTION=="add|change", SUBSYSTEM=="powercap", KERNEL=="intel-rapl:0", RUN+="${pkgs.coreutils}/bin/chgrp inference /sys%p/energy_uj", RUN+="${pkgs.coreutils}/bin/chmod 0440 /sys%p/energy_uj"
    '';

    systemd.services."kmsconvt@tty1" = {
      overrideStrategy = "asDropin";
      serviceConfig = {
        ExecStart = [
          ""
          "${kmsconCommand} -- ${session}"
        ];
        ReadOnlyPaths = [ "-${cfg.dataDir}" ];
      };
    };
  };
}
