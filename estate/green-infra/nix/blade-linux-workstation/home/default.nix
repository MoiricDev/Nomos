{ pkgs, ... }:
{
  home.username = "kmosoti";
  home.homeDirectory = "/home/kmosoti";
  home.stateVersion = "26.11";

  # Standalone Home Manager on Fedora Linux (CLI/services only; Fedora owns GPU stack)
  targets.genericLinux.enable = true;
  targets.genericLinux.gpu.enable = false;

  imports = [
    ./desktop.nix
    ./services.nix
    ./dev-tools.nix
  ];

  # Keep Home Manager itself managed via flake CLI (`home-manager switch --flake .#blade`)
  programs.home-manager.enable = true;
}
