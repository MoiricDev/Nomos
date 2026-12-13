{ config, pkgs, ... }:

{
  networking.hostName = "node-observability";

  greenInfra.secrets = {
    role = "observability";
    allowLlmCredentials = false;
    allowDriveCredentials = false;
  };

  greenInfra.wireguard = {
    enable = true;
    address = "fd10:100::4/64";
  };

  greenInfra.deadman = {
    enable = true;
    healthUrl = "http://[fd10:100::1]:8080/health";
    timeoutSeconds = 90;
  };

  # Durable non-tmpfs persistent disk for redb custody index and ZSTD Parquet telemetry partitions.
  fileSystems."/var/lib/fabrico11y" = {
    device = "/dev/disk/by-id/google-disk-node-observability-30g";
    fsType = "ext4";
    options = [ "nofail" "noatime" ];
  };

  greenInfra.observability = {
    enable = true;
    role = "receiver";
    receiverPort = 17440;
    receiverEndpoint = "[fd10:100::4]:17440";
    dataDir = "/var/lib/fabrico11y/collector";
    scratchDir = "/var/lib/fabrico11y/scratch";
    spindleConfigFile = "/var/lib/fabrico11y/spindle.json";
    serverConfigFile = "/var/lib/fabrico11y/server.json";
  };

  # Aligned with green_reconciler::governor::ServiceClass::Observability budgets.
  systemd.services.fabric-server.serviceConfig = {
    MemoryHigh = "384M";
    MemoryMax = "512M";
    CPUQuota = "100%";
    TasksMax = 96;
  };
}
