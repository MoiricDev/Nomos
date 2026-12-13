{ config, lib, pkgs, ... }:

let
  cfg = config.greenInfra.deadman;
in
{
  options.greenInfra.deadman = {
    enable = lib.mkEnableOption "90-second dead-man switch rollback for remote NixOS switches";

    healthUrl = lib.mkOption {
      type = lib.types.str;
      default = "http://[fd10:100::1]:8080/health";
      description = "IPv6 health probe required to disarm rollback.";
    };

    timeoutSeconds = lib.mkOption {
      type = lib.types.int;
      default = 90;
    };
  };

  config = lib.mkIf cfg.enable {
    systemd.services.green-infra-deadman = {
      description = "green-infra dead-man switch health verification & automatic rollback";
      serviceConfig = {
        Type = "oneshot";
        ExecStart = pkgs.writeShellScript "green-infra-deadman-check" ''
          set -eu
          if [ -f /run/green-infra-rollout-confirmed ]; then
            exit 0
          fi
          if ${pkgs.curl}/bin/curl --fail --silent --max-time 5 "${cfg.healthUrl}" >/dev/null; then
            touch /run/green-infra-rollout-confirmed
            exit 0
          fi
          echo "Dead-man switch triggered: health check failed; rolling back NixOS generation" >&2
          exec /run/current-system/sw/bin/nixos-rebuild switch --rollback
        '';
      };
    };

    systemd.timers.green-infra-deadman = {
      description = "Disarm or rollback NixOS switch after ${toString cfg.timeoutSeconds}s";
      wantedBy = [ "timers.target" ];
      timerConfig = {
        OnBootSec = "${toString cfg.timeoutSeconds}s";
        AccuracySec = "5s";
        Persistent = false;
      };
    };
  };
}
