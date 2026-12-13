{ config, pkgs, ... }:

{
  networking.hostName = "node-vcs";

  greenInfra.secrets = {
    role = "vcs";
    allowLlmCredentials = false;
    allowDriveCredentials = true;
  };

  greenInfra.wireguard = {
    enable = true;
    address = "fd10:100::2/64";
  };

  greenInfra.deadman = {
    enable = true;
    healthUrl = "http://[fd10:100::1]:8080/health";
    timeoutSeconds = 90;
  };

  greenInfra.observability = {
    enable = true;
    role = "collector";
  };

  networking.firewall.interfaces.wg0.allowedTCPPorts = [ 8081 ];

  systemd.services.green-infra-vcs = {
    description = "green-infra node-vcs authoritative VCS + 20 TB Drive packed store";
    after = [ "network-online.target" ];
    wants = [ "network-online.target" ];
    wantedBy = [ "multi-user.target" ];
    serviceConfig = {
      DynamicUser = true;
      StateDirectory = "green-infra-vcs";
      LoadCredentialEncrypted = [ "drive-access-token:/etc/green-infra/creds/drive-token.cred" ];
      ExecStart = "/usr/local/bin/node-vcs --bind [fd10:100::2]:8081 --data-dir /var/lib/green-infra-vcs --ctrl-ci-webhook http://[fd10:100::1]:8080/v1/ci/push --ctrl-quic [fd10:100::1]:8443";
      Restart = "on-failure";
      RestartSec = "3s";
      ProtectSystem = "strict";
      ProtectHome = true;
      PrivateTmp = true;
      NoNewPrivileges = true;
      MemoryHigh = "384M";
      MemoryMax = "512M";
      CPUQuota = "150%";
      TasksMax = 96;
      IOWeight = 80;
    };
  };
}
