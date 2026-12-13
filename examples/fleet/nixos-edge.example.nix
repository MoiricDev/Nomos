# Synthetic NixOS 26.11 edge-cell template consuming the edge-gpu-cell archetype.
{ pkgs, ... }:

{
  imports = [
    # In a private fleet flake, import:
    # nomos.nixosModules.archetype-edge-gpu-cell
  ];

  services.nomos.archetypes.edgeGpuCell = {
    enable = true;
    ulaAddress = "fd4e:6f6d:6f73:1::2";
    cellPackage = pkgs.nomos-cell;
    enableSystemSwitch = false;
    enableDriverLabSpecialisation = true;
    enableInferenceDataplane = true;
    trustedPublicKeys = [
      "nomos-cache-1:DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDD="
    ];
  };

  services.nomos.inferenceDataplane = {
    hugepages2MiB = 0;
    nvmeSchedulerNone = true;
    nvmeReadAheadKb = 0;
    exposeNgCharGroup = "inference";
    enableRealtimePriority = true;
    dataplaneMountPath = "/var/lib/nomos/dataplane";
    expectedFilesystemType = "ext4";
  };

  services.nomos.mesh = {
    deadmanRollback = {
      enable = true;
      graceSeconds = 180;
      probePeerIpv6 = "fd4e:6f6d:6f73::1";
    };
    peers = [
      {
        publicKey = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
        allowedIPs = [ "fd4e:6f6d:6f73::/48" ];
        endpoint = "[2001:db8:100::1]:51820";
        persistentKeepalive = 25;
      }
    ];
  };
}
