# User-level systemd services: hardened rclone Google Drive mount + weekly disk hygiene
{ pkgs, ... }:
let
  hygieneApp = pkgs.writeShellApplication {
    name = "workstation-hygiene";
    runtimeInputs = [ pkgs.coreutils pkgs.findutils pkgs.procps pkgs.nix ];
    text = ''
      echo "=== workstation-hygiene: $(date -Is) ==="

      # 1. Expire old Nix generations & unreferenced paths >14d only when idle
      if ! pgrep -x nix >/dev/null 2>&1; then
        nix-collect-garbage --delete-older-than 14d || true
      else
        echo "Skipping nix-collect-garbage: active nix process detected"
      fi

      # 2. Clean stale /data/tmp entries ONLY if no descendant was modified in <7d.
      #    Never follow symlinks (CWE-59 protection).
      if [ -d /data/tmp ] && [ ! -L /data/tmp ]; then
        find /data/tmp -mindepth 1 -maxdepth 1 -print0 | while IFS= read -r -d "" entry; do
          [ ! -L "$entry" ] || continue
          if [ -z "$(find "$entry" -mtime -7 -print -quit 2>/dev/null)" ]; then
            if [ -d "$entry" ]; then
              find "$entry" -type d -exec chmod u+w {} + 2>/dev/null || true
            fi
            rm -rf -- "$entry" 2>/dev/null || true
          fi
        done
      fi

      # 3. Prune uv cache only if no uv process holds the cache lock
      if command -v uv >/dev/null 2>&1 && ! pgrep -x uv >/dev/null 2>&1; then
        uv cache prune || true
      fi

      # 4. Report free-space floor compliance (target >= 20% free)
      df -hT /home /data
    '';
  };
in
{
  systemd.user.services.rclone-gdrive = {
    Unit = {
      Description = "rclone read-only Google Drive browser (moiric-hub)";
      Wants = [ "network-online.target" ];
      After = [ "network-online.target" ];
      StartLimitIntervalSec = 300;
      StartLimitBurst = 5;
      # Never stop/unmount an active ~/gdrive FUSE mount during home-manager switch
      X-SwitchMethod = "keep-old";
    };
    Service = {
      Type = "notify";
      ExecStartPre = "/usr/bin/mkdir -p %h/gdrive /data/rclone-cache";
      ExecStart = ''
        %h/.local/bin/rclone mount moiric-google-drive:moiric-hub %h/gdrive \
          --config %h/.config/rclone/rclone.conf \
          --read-only \
          --vfs-cache-mode full \
          --cache-dir /data/rclone-cache \
          --vfs-cache-max-size 2G \
          --vfs-cache-max-age 24h \
          --vfs-read-ahead 16M \
          --dir-cache-time 1h \
          --attr-timeout 5m \
          --poll-interval 1m \
          --timeout 15s \
          --contimeout 10s \
          --low-level-retries 2 \
          --retries 2
      '';
      ExecStop = "/usr/bin/fusermount3 -uz %h/gdrive";
      SuccessExitStatus = 143;
      Restart = "on-failure";
      RestartSec = 30;
    };
    Install = {
      WantedBy = [ "default.target" ];
    };
  };

  systemd.user.services.workstation-hygiene = {
    Unit = {
      Description = "Weekly workstation disk, Nix, and /data/tmp hygiene";
    };
    Service = {
      Type = "oneshot";
      ExecStart = "${hygieneApp}/bin/workstation-hygiene";
    };
  };

  systemd.user.timers.workstation-hygiene = {
    Unit = {
      Description = "Run weekly workstation disk hygiene";
    };
    Timer = {
      OnCalendar = "Sun *-*-* 04:00:00";
      Persistent = true;
    };
    Install = {
      WantedBy = [ "timers.target" ];
    };
  };
}
