{ config, lib, pkgs, modulesPath, ... }:

{
  imports = [
    "${modulesPath}/virtualisation/google-compute-image.nix"
  ];

  # Pure-IPv6 GCP guest baseline: no IPv4 reliance, SSH restricted to wg0 overlay.
  networking.useDHCP = lib.mkForce false;
  networking.useNetworkd = lib.mkForce true;
  networking.nftables.enable = true;

  systemd.network.enable = true;
  systemd.network.networks."10-gcp-ipv6" = {
    matchConfig.Name = "en* eth*";
    networkConfig = {
      DHCP = "ipv6";
      IPv6AcceptRA = true;
      LinkLocalAddressing = "ipv6";
    };
  };

  services.openssh = {
    enable = true;
    settings = {
      PasswordAuthentication = false;
      KbdInteractiveAuthentication = false;
      PermitRootLogin = "prohibit-password";
    };
  };

  # Only expose SSH inside the encrypted WireGuard IPv6 overlay.
  networking.firewall = {
    enable = true;
    allowedTCPPorts = lib.mkForce [ ];
    interfaces.wg0.allowedTCPPorts = [ 22 ];
  };

  # Keep journald memory footprint small for e2-micro/e2-small guests.
  services.journald.extraConfig = ''
    SystemMaxUse=128M
    RuntimeMaxUse=32M
  '';

  system.stateVersion = "24.11";
}
