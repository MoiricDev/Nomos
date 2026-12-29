{ config, lib, ... }:

let
  cfg = config.services.nomos.archetypes.gceObservabilityStore;
in
{
  imports = [
    ../modules/default.nix
  ];

  options.services.nomos.archetypes.gceObservabilityStore = {
    enable = lib.mkEnableOption "Nomos NixOS 26.11 iterable GCE Spot FabricO11y canonical observability store appliance archetype";

    ulaAddress = lib.mkOption {
      type = lib.types.str;
      default = "fd4e:6f6d:6f73::11";
      description = "Observability store ULA IPv6 address (without prefix length) assigned to wg-nomos and OpenSSH.";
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

    listenOnWireguardUla = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = "Bind FabricO11y directly to ulaAddress instead of 127.0.0.1 loopback tunnel ingress.";
    };

    fabricPort = lib.mkOption {
      type = lib.types.port;
      default = 17440;
      description = "TCP listener port for FabricO11y Spindle sessions.";
    };

    maxConnections = lib.mkOption {
      type = lib.types.int;
      default = 32;
      description = "Concurrent Spindle session cap (1..=32).";
    };

    quotaBytes = lib.mkOption {
      type = lib.types.int;
      default = 17179869184;
      description = "Canonical append-only store quota in bytes.";
    };

    projectionQuotaBytes = lib.mkOption {
      type = lib.types.int;
      default = 17179869184;
      description = "Materialized projection store quota in bytes.";
    };

    persistentDiskDevice = lib.mkOption {
      type = lib.types.str;
      default = "/dev/disk/by-id/google-fabrico11y-canonical-01";
      description = "Detached non-auto-delete GCE persistent disk device mounted at /var/lib/fabrico11y.";
    };

    fabricPackage = lib.mkOption {
      type = lib.types.nullOr lib.types.package;
      default = null;
      description = "Optional package providing fabric-server.";
    };

    enrolledOrigins = lib.mkOption {
      type = lib.types.listOf (
        lib.types.submodule {
          options = {
            originId = lib.mkOption {
              type = lib.types.str;
              description = "Unique Spindle origin identifier.";
            };
            credentialFile = lib.mkOption {
              type = lib.types.str;
              description = "Canonical 0600 credential file path.";
            };
          };
        }
      );
      default = [
        {
          originId = "blade";
          credentialFile = "/var/lib/fabrico11y/credentials/blade.tok";
        }
        {
          originId = "g15-01";
          credentialFile = "/var/lib/fabrico11y/credentials/g15-01.tok";
        }
        {
          originId = "colab-moirai";
          credentialFile = "/var/lib/fabrico11y/credentials/colab-moirai.tok";
        }
        {
          originId = "gcp-spot";
          credentialFile = "/var/lib/fabrico11y/credentials/gcp-spot.tok";
        }
        {
          originId = "do-01";
          credentialFile = "/var/lib/fabrico11y/credentials/do-01.tok";
        }
        {
          originId = "do-02";
          credentialFile = "/var/lib/fabrico11y/credentials/do-02.tok";
        }
        {
          originId = "cloud-self-telemetry";
          credentialFile = "/var/lib/fabrico11y/credentials/cloud-self-telemetry.tok";
        }
      ];
      description = "Default fleet Spindle origin enrollments on the canonical cloud store.";
    };

    journalMaxUse = lib.mkOption {
      type = lib.types.str;
      default = "256M";
      description = "Maximum persistent journald disk usage on the observability store VM.";
    };
  };

  config = lib.mkIf cfg.enable {
    system.stateVersion = lib.mkDefault "26.11";
    system.etc.overlay.enable = lib.mkDefault true;
    services.userborn.enable = lib.mkDefault true;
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
        X11Forwarding = lib.mkDefault false;
      };
    };

    services.nomos.ipv6.enable = lib.mkDefault true;

    services.nomos.secrets = {
      enable = lib.mkDefault true;
      enableTpm2 = lib.mkDefault false;
    };

    services.nomos.mesh = {
      enable = lib.mkDefault true;
      addresses = lib.mkDefault [ "${cfg.ulaAddress}/${toString cfg.ulaPrefixLength}" ];
      allowedTcpPorts = lib.mkDefault (
        [ cfg.sshPort ] ++ lib.optional cfg.listenOnWireguardUla cfg.fabricPort
      );
    };

    services.nomos.fabrico11yCloudStore = {
      enable = lib.mkDefault true;
      package = lib.mkIf (cfg.fabricPackage != null) (lib.mkDefault cfg.fabricPackage);
      dataDir = lib.mkDefault "/var/lib/fabrico11y";
      detachedPersistentDisk = lib.mkDefault true;
      managePersistentMount = lib.mkDefault true;
      persistentDiskDevice = lib.mkDefault cfg.persistentDiskDevice;
      persistentDiskFsType = lib.mkDefault "ext4";
      listenAddress = lib.mkDefault (if cfg.listenOnWireguardUla then cfg.ulaAddress else "127.0.0.1");
      port = lib.mkDefault cfg.fabricPort;
      maxConnections = lib.mkDefault cfg.maxConnections;
      quotaBytes = lib.mkDefault cfg.quotaBytes;
      projectionQuotaBytes = lib.mkDefault cfg.projectionQuotaBytes;
      spotTerminationAction = lib.mkDefault "STOP";
      autoDeleteDataDisk = lib.mkDefault false;
      enrolledOrigins = lib.mkDefault cfg.enrolledOrigins;
    };
  };
}
