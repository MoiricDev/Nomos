{ config, lib, pkgs, ... }:

let
  cfg = config.services.nomos.mesh;
  derivedMtu = cfg.outerPmtu - 80;
  ulaPrefixHead = (lib.removeSuffix "::/48" cfg.ulaPrefix) + ":";
  peerSubmodule = lib.types.submodule {
    options = {
      publicKey = lib.mkOption {
        type = lib.types.str;
        description = "Base64 WireGuard public key for the remote peer.";
      };

      allowedIPs = lib.mkOption {
        type = lib.types.listOf lib.types.str;
        example = [ "fd4e:6f6d:6f73:1::2/128" ];
        description = "Pure-IPv6 ULA CIDR routes inside fd4e:6f6d:6f73::/48 allowed for this peer.";
      };

      endpoint = lib.mkOption {
        type = lib.types.nullOr lib.types.str;
        default = null;
        example = "[2001:db8::2]:51820";
        description = "Optional remote UDP endpoint.";
      };

      persistentKeepalive = lib.mkOption {
        type = lib.types.ints.between 0 65535;
        default = 25;
        description = "WireGuard persistent keepalive interval in seconds.";
      };
    };
  };
in
{
  options.services.nomos.mesh = {
    enable = lib.mkEnableOption "Nomos declarative kernel-WireGuard ULA mesh (wg-nomos)";

    interfaceName = lib.mkOption {
      type = lib.types.str;
      default = "wg-nomos";
      description = "Kernel WireGuard interface name.";
    };

    outerPmtu = lib.mkOption {
      type = lib.types.ints.between 1280 9000;
      default = 1420;
      description = "Measured outer IPv6 path MTU; wg-nomos MTU is set to outerPmtu - 80.";
    };

    ulaPrefix = lib.mkOption {
      type = lib.types.str;
      default = "fd4e:6f6d:6f73::/48";
      description = "RFC 4193 ULA prefix for the Nomos control mesh.";
    };

    addresses = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [ "fd4e:6f6d:6f73::1/48" ];
      description = "Local ULA IPv6 addresses assigned to wg-nomos.";
    };

    listenPort = lib.mkOption {
      type = lib.types.port;
      default = 51820;
      description = "UDP port opened in the firewall for WireGuard transport.";
    };

    enableUdpGroGso = lib.mkOption {
      type = lib.types.bool;
      default = true;
      description = "Enable UDP GSO/GRO offload on wg-nomos to leverage Linux 7.3 larger TCP segment aggregation inside UDP tunnels.";
    };

    privateKeyFile = lib.mkOption {
      type = lib.types.path;
      default = "/run/credentials/wg-nomos/private.key";
      description = "Path to root-readable WireGuard private key file.";
    };

    peers = lib.mkOption {
      type = lib.types.listOf peerSubmodule;
      default = [ ];
      description = "Declarative kernel-WireGuard mesh peers.";
    };

    allowedTcpPorts = lib.mkOption {
      type = lib.types.listOf lib.types.port;
      default = [ 7440 ];
      description = "TCP ports permitted inbound on wg-nomos from fd4e:6f6d:6f73::/48.";
    };

    allowedUdpPorts = lib.mkOption {
      type = lib.types.listOf lib.types.port;
      default = [ 7443 ];
      description = "UDP ports permitted inbound on wg-nomos from fd4e:6f6d:6f73::/48.";
    };

    deadmanRollback = {
      enable = lib.mkOption {
        type = lib.types.bool;
        default = true;
        description = "Arm the one-shot deadman rollback guard when wg-nomos mesh is enabled.";
      };

      graceSeconds = lib.mkOption {
        type = lib.types.ints.between 30 3600;
        default = 180;
        description = "Deadman probe grace delay in seconds.";
      };

      probePeerIpv6 = lib.mkOption {
        type = lib.types.nullOr lib.types.str;
        default = null;
        example = "fd4e:6f6d:6f73:1::1";
        description = "Optional mesh ULA peer IPv6 address verified by the deadman rollback probe.";
      };
    };

    inferenceSlice = {
      enable = lib.mkEnableOption "Bounded cgroup v2 inference peer slice and Halda-DP PSI yield policy (ADR 0039)";

      memoryMax = lib.mkOption {
        type = lib.types.str;
        default = "6G";
        description = "Hard cgroup v2 MemoryMax cap for the disaggregated MoE peer slice.";
      };

      memorySwapMax = lib.mkOption {
        type = lib.types.str;
        default = "0";
        description = "Hard cgroup v2 MemorySwapMax cap (0 forbids swap churn on daily-driver peers).";
      };

      cpuQuota = lib.mkOption {
        type = lib.types.str;
        default = "300%";
        description = "Maximum CPUQuota allocated to the remote MoE inference slice.";
      };

      cpuWeight = lib.mkOption {
        type = lib.types.ints.between 1 10000;
        default = 10;
        description = "Low cgroup v2 CPUWeight so interactive workstation sessions preempt remote inference.";
      };

      ioWeight = lib.mkOption {
        type = lib.types.ints.between 1 10000;
        default = 10;
        description = "Low cgroup v2 IOWeight for remote MoE inference workers.";
      };

      psiYieldThresholdBps = lib.mkOption {
        type = lib.types.ints.between 1 10000;
        default = 2500;
        description = "Live PSI some avg10 basis-point ceiling at which Halda-DP excludes this peer.";
      };

      maxStageRttUs = lib.mkOption {
        type = lib.types.ints.positive;
        default = 2000;
        description = "Maximum tolerated remote stage RTT in microseconds before Halda-DP excludes a peer.";
      };
    };
  };

  config = lib.mkIf cfg.enable {
    assertions = [
      {
        assertion = derivedMtu >= 1200;
        message = "services.nomos.mesh.outerPmtu must yield MTU >= 1200 (outerPmtu >= 1280).";
      }
      {
        assertion = lib.hasPrefix "fd" cfg.ulaPrefix && lib.hasSuffix "::/48" cfg.ulaPrefix;
        message = "services.nomos.mesh.ulaPrefix must be an RFC 4193 /48 ULA prefix ending in ::/48.";
      }
      {
        assertion = lib.all (addr: lib.hasPrefix ulaPrefixHead addr) cfg.addresses;
        message = "services.nomos.mesh.addresses must lie inside ${cfg.ulaPrefix}.";
      }
      {
        assertion = lib.all (p: lib.all (cidr: lib.hasPrefix ulaPrefixHead cidr) p.allowedIPs) cfg.peers;
        message = "services.nomos.mesh.peers[*].allowedIPs must lie inside ${cfg.ulaPrefix}.";
      }
    ];

    networking.firewall.allowedUDPPorts = [ cfg.listenPort ];

    networking.wireguard.enable = true;
    networking.wireguard.interfaces.${cfg.interfaceName} = {
      ips = cfg.addresses;
      listenPort = cfg.listenPort;
      mtu = derivedMtu;
      privateKeyFile = toString cfg.privateKeyFile;
      postSetup = lib.mkIf cfg.enableUdpGroGso ''
        ${pkgs.ethtool}/bin/ethtool -K ${cfg.interfaceName} tx-udp-segmentation on gro on || true
      '';
      peers = map (p: {
        inherit (p) publicKey allowedIPs persistentKeepalive;
      } // lib.optionalAttrs (p.endpoint != null) {
        inherit (p) endpoint;
      }) cfg.peers;
    };

    networking.nftables.enable = true;
    networking.nftables.tables.nomos-mesh = {
      family = "inet";
      content = ''
        chain input {
          type filter hook input priority 0; policy accept;
          iifname != "${cfg.interfaceName}" accept
          ct state established,related accept
          meta l4proto ipv6-icmp accept
          ${lib.optionalString (cfg.allowedTcpPorts != [ ]) ''
            ip6 saddr ${cfg.ulaPrefix} tcp dport { ${lib.concatMapStringsSep ", " toString cfg.allowedTcpPorts} } accept
          ''}
          ${lib.optionalString (cfg.allowedUdpPorts != [ ]) ''
            ip6 saddr ${cfg.ulaPrefix} udp dport { ${lib.concatMapStringsSep ", " toString cfg.allowedUdpPorts} } accept
          ''}
          drop
        }

        chain output {
          type filter hook output priority 0; policy accept;
          oifname != "${cfg.interfaceName}" accept
          ip6 daddr ${cfg.ulaPrefix} accept
          drop
        }
      '';
    };

    services.nomos.deadmanRollback = lib.mkIf cfg.deadmanRollback.enable {
      enable = lib.mkDefault true;
      graceSeconds = lib.mkDefault cfg.deadmanRollback.graceSeconds;
      probePeerIpv6 = lib.mkDefault cfg.deadmanRollback.probePeerIpv6;
    };

    systemd.slices.nomos-mesh-inference = lib.mkIf cfg.inferenceSlice.enable {
      description = "Nomos Bounded Disaggregated MoE Inference Peer Slice";
      sliceConfig = {
        CPUAccounting = true;
        MemoryAccounting = true;
        IOAccounting = true;
        TasksAccounting = true;
        MemoryMax = cfg.inferenceSlice.memoryMax;
        MemorySwapMax = cfg.inferenceSlice.memorySwapMax;
        CPUQuota = cfg.inferenceSlice.cpuQuota;
        CPUWeight = cfg.inferenceSlice.cpuWeight;
        IOWeight = cfg.inferenceSlice.ioWeight;
      };
    };

    environment.etc."nomos/halda-mesh.json" = lib.mkIf cfg.inferenceSlice.enable {
      text =
        builtins.toJSON {
          psi_yield_threshold_bps = cfg.inferenceSlice.psiYieldThresholdBps;
          max_stage_rtt_us = cfg.inferenceSlice.maxStageRttUs;
          memory_max = cfg.inferenceSlice.memoryMax;
          memory_swap_max = cfg.inferenceSlice.memorySwapMax;
          cpu_quota = cfg.inferenceSlice.cpuQuota;
        }
        + "\n";
    };

    environment.systemPackages = [ pkgs.wireguard-tools ] ++ lib.optional cfg.enableUdpGroGso pkgs.ethtool;
  };
}
