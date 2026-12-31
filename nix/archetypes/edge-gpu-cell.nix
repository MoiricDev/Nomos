{ config, lib, ... }:

let
  cfg = config.services.nomos.archetypes.edgeGpuCell;
in
{
  imports = [
    ../modules/default.nix
  ];

  options.services.nomos.archetypes.edgeGpuCell = {
    enable = lib.mkEnableOption "Nomos NixOS 26.11 edge and accelerator cell appliance archetype";

    ulaAddress = lib.mkOption {
      type = lib.types.str;
      default = "fd4e:6f6d:6f73:1::2";
      description = "Edge cell ULA IPv6 address (without prefix length) assigned to wg-nomos.";
    };

    ulaPrefixLength = lib.mkOption {
      type = lib.types.ints.between 48 128;
      default = 48;
      description = "Prefix length paired with ulaAddress on wg-nomos.";
    };

    cellPackage = lib.mkOption {
      type = lib.types.nullOr lib.types.package;
      default = null;
      description = "Optional package providing nomos-cell; passed through to services.nomos.cell.package when set.";
    };

    enableSystemSwitch = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = "Run nomos-cell in system-switch mode instead of unprivileged DynamicUser mode.";
    };

    trustedPublicKeys = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [ "nomos-cache-1:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=" ];
      description = "Public signing keys trusted for the host-local [::1]:7441 binary-cache proxy.";
    };

    journalMaxUse = lib.mkOption {
      type = lib.types.str;
      default = "512M";
      description = "Maximum persistent journald disk usage on the edge cell.";
    };

    enableDriverLabSpecialisation = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = "Generate a selectable gpu-driver-lab SystemGeneration specialisation profile.";
    };

    enableInferenceDataplane = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = "Enable the zero-copy inference dataplane host module (ADR 0034).";
    };

    enableSovereignSeam = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = "Enable the sovereign Spindle/Acumen/HexCore/Milieu service and observability seam.";
    };

    enableSiliconGovernor = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = "Enable the phase-aware Silicon Governor host module (ADR 0039).";
    };

    enableG15Hud = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = "Show the live FabricO11y flight deck on tty1. Also set services.nomos.g15Hud.package and .user.";
    };
  };

  config = lib.mkIf cfg.enable {
    system.stateVersion = lib.mkDefault "26.11";
    services.userborn.enable = lib.mkDefault true;

    services.journald.settings.Journal = {
      SystemMaxUse = lib.mkDefault cfg.journalMaxUse;
    };

    services.nomos.ipv6.enable = lib.mkDefault true;
    services.nomos.secrets.enable = lib.mkDefault true;

    services.nomos.mesh = {
      enable = lib.mkDefault true;
      addresses = lib.mkDefault [ "${cfg.ulaAddress}/${toString cfg.ulaPrefixLength}" ];
    };

    services.nomos.cell = {
      enable = lib.mkDefault true;
      package = lib.mkIf (cfg.cellPackage != null) (lib.mkDefault cfg.cellPackage);
      mode = lib.mkDefault (if cfg.enableSystemSwitch then "system-switch" else "unprivileged");
    };

    services.nomos.binaryCache = {
      enable = lib.mkDefault true;
      substituters = lib.mkDefault [ "http://[::1]:7441" ];
      trustedPublicKeys = lib.mkDefault cfg.trustedPublicKeys;
      netrcFile = lib.mkDefault null;
    };

    services.nomos.inferenceDataplane = lib.mkIf cfg.enableInferenceDataplane {
      enable = lib.mkDefault true;
    };

    services.nomos.sovereignSeam = lib.mkIf cfg.enableSovereignSeam {
      enable = lib.mkDefault true;
    };

    services.nomos.siliconGovernor = lib.mkIf cfg.enableSiliconGovernor {
      enable = lib.mkDefault true;
    };

    services.nomos.g15Hud = lib.mkIf cfg.enableG15Hud {
      enable = lib.mkDefault true;
    };

    services.nomos.kernelLtsTuning = {
      enable = lib.mkDefault true;
      zram.algorithm = lib.mkDefault "zstd";
      zram.memoryPercent = lib.mkDefault 50;
      enableMultiVmKsm = lib.mkDefault false;
    };

    specialisation = lib.mkIf cfg.enableDriverLabSpecialisation {
      gpu-driver-lab.configuration = {
        system.nixos.tags = [ "gpu-driver-lab" ];
        services.nomos.cell.mode = lib.mkOverride 900 "system-switch";
      };
    };
  };
}
