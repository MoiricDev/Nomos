# Declarative system daemon, user-session, and deferred OS invariants for fedora-blade
{
  nixDaemonDropInPath = "/etc/systemd/system/nix-daemon.service.d/workstation.conf";

  nixDaemonDropIn = ''
    # Managed by blade-linux-workstation
    # Keep background Nix daemon builds from starving interactive desktop I/O & UI
    [Service]
    Nice=15
    CPUWeight=25
    IOWeight=20
    MemoryHigh=16G
  '';

  # Reference /etc/nix/nix.conf settings (keep secret-key-files local, never in Nix store)
  nixConfNotes = ''
    # Recommended /etc/nix/nix.conf delta for fedora-blade:
    #   max-jobs = 4
    #   cores = 2
    #   extra-substituters = https://nix-community.cachix.org s3://moiric-offload-cache/nix?endpoint=storage.googleapis.com&region=us-central1
    #   extra-trusted-public-keys = nix-community.cachix.org-1:mB9FSh9qf2dCimDSUo8Zy7bkq5CX+/rkCWyvRCYg3Fs= <moiric-offload-nix-public-key>
  '';

  online = {
    tunedProfile = "balanced";
    disabledUnits = [
      "plocate-updatedb.timer"
    ];
    enabledUnits = [
      "fstrim.timer"
      "thermald.service"
      "nvidia-powerd.service"
      "systemd-oomd.service"
    ];
    appSliceMemoryHigh = "infinity";
    rcloneUserService = "rclone-gdrive.service";
  };

  deferred = {
    fedoraVersion = "45";
    minKernelVersion = "7.4.1";
  };
}
