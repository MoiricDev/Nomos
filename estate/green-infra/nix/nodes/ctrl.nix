{ config, pkgs, ... }:

{
  networking.hostName = "node-ctrl";

  greenInfra.secrets = {
    role = "ctrl";
    allowLlmCredentials = true;
    allowDriveCredentials = false;
  };

  greenInfra.wireguard = {
    enable = true;
    address = "fd10:100::1/64";
    listenPort = 51820;
  };

  greenInfra.deadman = {
    enable = true;
    healthUrl = "http://[::1]:8080/health";
    timeoutSeconds = 90;
  };

  greenInfra.observability = {
    enable = true;
    role = "collector";
  };

  # Expose broker API & quinn-proto QUIC RPC exclusively over WireGuard wg0 (never public IPv6).
  networking.firewall.interfaces.wg0.allowedTCPPorts = [ 8080 ];
  networking.firewall.interfaces.wg0.allowedUDPPorts = [ 8443 ];

  systemd.services.green-infra-ctrl = {
    description = "green-infra node-ctrl zero-trust LLM lease broker, predictive governor & QUIC/WASM head";
    after = [ "network-online.target" ];
    wants = [ "network-online.target" ];
    wantedBy = [ "multi-user.target" ];
    serviceConfig = {
      DynamicUser = true;
      StateDirectory = "green-infra-ctrl";
      LoadCredentialEncrypted = [ "llm-api-key:/etc/green-infra/creds/llm-api-key.cred" ];
      ExecStart = "/usr/local/bin/node-ctrl --bind [fd10:100::1]:8080 --quic-bind [fd10:100::1]:8443 --project moiric --db /var/lib/green-infra-ctrl/leases.sqlite";
      Restart = "on-failure";
      RestartSec = "3s";
      ProtectSystem = "strict";
      ProtectHome = true;
      PrivateTmp = true;
      NoNewPrivileges = true;
      MemoryHigh = "192M";
      MemoryMax = "256M";
      CPUQuota = "100%";
      TasksMax = 64;
      IOWeight = 100;
    };
  };
}
