{ lib, pkgs, ... }:
{
  imports = [
    # contains your disk format and partitioning configuration.
    ../../modules/disko.nix
    # this file is shared among all machines
    ../../modules/shared.nix
    # enables GNOME desktop (optional)
    ../../modules/gnome.nix
  ];

  # Seed Clan's controller vars only from the existing SOPS-backed identity.
  # Missing or undecryptable source fails vars generation; there is no random
  # identity fallback for the already-established ZeroTier network.
  assertions = [
    {
      assertion =
        builtins.pathExists ../../sops/secrets/user-zerotier-identity-secret/secret
        && builtins.pathExists ../../vars/shared/zerotier-network-zerotier/network-id/value;
      message = "The existing ZeroTier identity source and network ID are required; refusing to generate a replacement or new network.";
    }
  ];

  clan.core.vars.generators."zerotier-identity-user" = {
    script = lib.mkForce ''
      ${pkgs.bash}/bin/bash ${../../scripts/zerotier-identity-source.sh} ${../../sops/secrets/user-zerotier-identity-secret/secret} ${../../vars/shared/zerotier-network-zerotier/network-id/value} "$out"
    '';
    runtimeInputs = lib.mkForce [
      pkgs.bash
      pkgs.sops
    ];
  };

  nix.settings.experimental-features = [
    "nix-command"
    "flakes"
    "ca-derivations"
  ];

  # This is your user login name.
  users.users.user.name = "user";

  # Set this for clan commands use ssh i.e. `clan machines update`
  # If you change the hostname, you need to update this line to root@<new-hostname>
  # This only works however if you have avahi running on your admin machine else use IP
  clan.core.networking.targetHost = "root@10.0.0.252";

  # You can get your disk id by running the following command on the installer:
  # Replace <IP> with the IP of the installer printed on the screen or by running the `ip addr` command.
  # ssh root@<IP> lsblk --output NAME,ID-LINK,FSTYPE,SIZE,MOUNTPOINT
  disko.devices.disk.main.device = "/dev/disk/by-id/nvme-eui.002538b9114010ec";

  # IMPORTANT! Add your SSH key here
  # e.g. > cat ~/.ssh/id_ed25519.pub
  users.users.root.openssh.authorizedKeys.keys = [
    ''
      ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIO3eHr75J9luI8W+f6FaOpdK37h+Tp+W2H18iJ7Azy00 user@amd
    ''
  ];

  # Zerotier is configured through the clan inventory (zerotier instance
  # in lib/default.nix): this machine is the network controller. Once a
  # node is accepted the controller can be offline and routing still works.
}
