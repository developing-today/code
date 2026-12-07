{ inputs, ... }:
{
  imports = [ inputs.home-manager.nixosModules.home-manager ];
  home-manager.useUserPackages = true;
  home-manager.useGlobalPkgs = true;
  home-manager.backupFileExtension = "backup";
  # A second clash on the same path finds the earlier `.backup` already there,
  # and without this Home Manager aborts the whole user activation
  # ("would be clobbered"), so merged user-unit changes never reach the laptop.
  home-manager.overwriteBackup = true;
}
