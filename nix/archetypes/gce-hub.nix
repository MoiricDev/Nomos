{ config, lib, ... }:

let
  cfg = config.services.nomos.archetypes.gceHub;
in
{
  imports = [
    ../modules/default.nix
  ];

  options.services.nomos.archetypes.gceHub = {
    enable = lib.mkEnableOption "Nomos NixOS 26.11 headless GCE control-hub appliance archetype";

    ulaAddress = lib.mkOption {
      type = lib.types.str;
      default = "fd4e:6f6d:6f73::1";
      description = "Control-hub ULA IPv6 address (without prefix length) assigned to wg-nomos and OpenSSH.";
    };

    ulaPrefixLength = lib.mkOption {
      type = lib.types.ints.between 48 128;
      default = 48;
      description = "Prefix length paired with ulaAddress on wg-nomos.";
    };

    sshPort = lib.mkOption {
      type = lib.types.port;
      default = 22;
      description = "TCP port for hardened OpenSSH listening solely on ulaAddress over wg-nomos.";
    };

    loomPackage = lib.mkOption {
      type = lib.types.nullOr lib.types.package;
      default = null;
      description = "Optional package providing nomos-loom; passed through to services.nomos.loom.package when set.";
    };

    nodeName = lib.mkOption {
      type = lib.types.str;
      default = "demo-hub";
      description = "Logical hub node name reported by nomos-loom.";
    };

    journalMaxUse = lib.mkOption {
      type = lib.types.str;
      default = "256M";
      description = "Maximum persistent journald disk usage on the headless hub.";
    };
  };

  config = lib.mkIf cfg.enable {
    system.stateVersion = lib.mkDefault "26.11";
    system.etc.overlay.enable = lib.mkDefault true;
    services.userborn.enable = lib.mkDefault true;
    # Single-user immutable appliance posture (not a Nix 2.35 daemonless mode).
    nix.daemon.enable = lib.mkDefault false;

    services.journald.settings.Journal = {
      SystemMaxUse = lib.mkDefault cfg.journalMaxUse;
    };

    services.openssh = {
      enable = lib.mkDefault true;
      openFirewall = lib.mkDefault false;
      listenAddresses = lib.mkDefault [
        {
          addr = cfg.ulaAddress;
          port = cfg.sshPort;
        }
      ];
      settings = {
        PermitRootLogin = lib.mkDefault "no";
        PasswordAuthentication = lib.mkDefault false;
        KbdInteractiveAuthentication = lib.mkDefault false;
        AllowAgentForwarding = lib.mkDefault false;
        X11Forwarding = lib.mkDefault false;
      };
    };

    services.nomos.ipv6.enable = lib.mkDefault true;
    services.nomos.kernelLtsTuning = {
      enable = lib.mkDefault true;
      enableMultiVmKsm = lib.mkDefault false;
    };

    services.nomos.secrets = {
      enable = lib.mkDefault true;
      enableTpm2 = lib.mkDefault false;
    };

    services.nomos.mesh = {
      enable = lib.mkDefault true;
      addresses = lib.mkDefault [ "${cfg.ulaAddress}/${toString cfg.ulaPrefixLength}" ];
      allowedTcpPorts = lib.mkDefault [ cfg.sshPort 7440 ];
      allowedUdpPorts = lib.mkDefault [ 7443 ];
    };

    services.nomos.loom = {
      enable = lib.mkDefault true;
      package = lib.mkIf (cfg.loomPackage != null) (lib.mkDefault cfg.loomPackage);
      listenAddress = lib.mkDefault "[${cfg.ulaAddress}]:7440";
      quicListenAddress = lib.mkDefault "[${cfg.ulaAddress}]:7443";
      nodeName = lib.mkDefault cfg.nodeName;
    };
  };
}
