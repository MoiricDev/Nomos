{ config, lib, pkgs, ... }:

let
  cfg = config.services.nomos.deadmanRollback;
  sentinelPath = "/run/nomos-switch-pending";
  attemptGuardPath = "/run/nomos-deadman-attempted";
in
{
  options.services.nomos.deadmanRollback = {
    enable = lib.mkEnableOption "Nomos one-shot post-switch deadman health-check rollback guard";

    healthUrl = lib.mkOption {
      type = lib.types.str;
      default = "http://[::1]:7440/health";
      description = "Local pure-IPv6 control health endpoint verified once after activation.";
    };

    graceSeconds = lib.mkOption {
      type = lib.types.ints.between 30 3600;
      default = 180;
      description = "One-shot delay after boot/switch before the deadman probe evaluates system health.";
    };

    probePeerIpv6 = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = null;
      example = "fd4e:6f6d:6f73::1";
      description = "Optional peer IPv6 address verified via ICMPv6 ping alongside healthUrl.";
    };

    unixSocket = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = null;
      example = "/run/mosoti-web/server.sock";
      description = "Optional Unix domain socket path passed to curl --unix-socket for healthUrl probes.";
    };
  };

  config = lib.mkIf cfg.enable {
    # Arm the one-shot post-switch sentinel on both reboot and live switch activations,
    # unless a rollback attempt already ran for this boot/switch cycle.
    system.activationScripts.nomosDeadmanArm = lib.stringAfter [ "etc" ] ''
      if [ ! -e ${attemptGuardPath} ]; then
        umask 077
        : > ${sentinelPath}
        if [ -d /run/systemd/system ]; then
          ${pkgs.systemd}/bin/systemctl --no-block restart nomos-deadman-rollback.timer >/dev/null 2>&1 || true
        fi
      fi
    '';

    systemd.services.nomos-deadman-rollback = {
      description = "Nomos One-Shot Deadman Connectivity Guard";
      after = [ "network-online.target" ];
      wants = [ "network-online.target" ];
      unitConfig = {
        ConditionPathExists = sentinelPath;
        ConditionPathExistsGlob = "!${attemptGuardPath}";
      };
      serviceConfig = {
        Type = "oneshot";
        ExecStart = pkgs.writeShellScript "nomos-deadman-check" ''
          set -euo pipefail
          if [ ! -e ${sentinelPath} ] || [ -e ${attemptGuardPath} ]; then
            exit 0
          fi

          rollback_once() {
            local reason="$1"
            echo "nomos deadman probe failed ($reason); attempting single rollback" >&2
            umask 077
            : > ${attemptGuardPath}
            rm -f ${sentinelPath}

            local current_sys prev_sys best_gen link gen target
            current_sys=$(readlink -f /run/current-system || true)
            prev_sys=""
            best_gen=0
            for link in /nix/var/nix/profiles/system-*-link; do
              [ -e "$link" ] || continue
              gen="''${link##*/system-}"
              gen="''${gen%-link}"
              case "$gen" in
                ""|*[!0-9]*) continue ;;
              esac
              target=$(readlink -f "$link" || continue)
              if [ "$target" != "$current_sys" ] && [ "$gen" -gt "$best_gen" ] && [ -x "$target/bin/switch-to-configuration" ]; then
                best_gen="$gen"
                prev_sys="$target"
              fi
            done
            if [ -z "$prev_sys" ]; then
              echo "nomos deadman probe failed ($reason); no previous system generation found" >&2
              exit 1
            fi
            exec "$prev_sys/bin/switch-to-configuration" switch
          }

          if ! ${pkgs.curl}/bin/curl -fsS --max-time 5 ${lib.optionalString (cfg.unixSocket != null) "--unix-socket ${lib.escapeShellArg cfg.unixSocket} "}${lib.escapeShellArg cfg.healthUrl} >/dev/null; then
            rollback_once "healthUrl ${cfg.healthUrl}"
          fi
          ${lib.optionalString (cfg.probePeerIpv6 != null) ''
            if ! ${pkgs.iputils}/bin/ping -6 -c 1 -W 3 ${lib.escapeShellArg cfg.probePeerIpv6} >/dev/null; then
              rollback_once "probePeerIpv6 ${cfg.probePeerIpv6}"
            fi
          ''}

          # Health checks passed: disarm sentinel so no further checks or rollbacks run.
          rm -f ${sentinelPath}
        '';
      };
    };

    # Strictly one-shot timer (no OnUnitActiveSec) so transient blips never loop rollbacks.
    systemd.timers.nomos-deadman-rollback = {
      description = "One-Shot Post-Switch Nomos Deadman Connectivity Check";
      wantedBy = [ "timers.target" ];
      timerConfig = {
        OnBootSec = "${toString cfg.graceSeconds}s";
        OnActiveSec = "${toString cfg.graceSeconds}s";
        Unit = "nomos-deadman-rollback.service";
      };
    };
  };
}
