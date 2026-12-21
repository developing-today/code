{ inputs, pkgs, ... }:
{
  hardware.graphics = {
    enable = true;
    enable32Bit = true;
    # package = inputs.hyprland.inputs.nixpkgs.legacyPackages.${pkgs.stdenv.hostPlatform.system}.mesa.drivers;
    # package32 = inputs.hyprland.inputs.nixpkgs.legacyPackages.${pkgs.stdenv.hostPlatform.system}.pkgsi686Linux.mesa.drivers;
    extraPackages = [ pkgs.mesa ];
  };
  programs.hyprland = {
    enable = true;
    # Master build: hyprland dropped hyprlang/.conf support, so the Lua config
    # in config/hypr/hyprland.lua requires this rather than the nixpkgs 0.56.2
    # package. Keep package and portalPackage in sync, per
    # https://wiki.hypr.land/nix/installing-hyprland-on-nixos/
    package = inputs.hyprland.packages.${pkgs.stdenv.hostPlatform.system}.hyprland;
    portalPackage =
      inputs.hyprland.packages.${pkgs.stdenv.hostPlatform.system}.xdg-desktop-portal-hyprland;
    xwayland = {
      enable = true;
    };
  };
}
