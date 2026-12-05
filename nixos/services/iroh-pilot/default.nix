{
  inputs,
  lib,
  pkgs,
  ...
}:
let
  deploy = inputs.self.packages.${pkgs.stdenv.hostPlatform.system}.deploy;
  sourceRev = inputs.self.rev or inputs.self.dirtyRev or "unknown";
  activation = pkgs.writeShellApplication {
    name = "iroh-pilot-deploy";
    inheritPath = false;
    runtimeInputs = [
      deploy
      pkgs.nix
      pkgs.systemd
      pkgs.curl
      pkgs.coreutils
    ];
    text = ''
      # Argument contract (#3352): this root unit deploys exactly the
      # two registered Iroh targets and accepts no caller-controlled args.
      if (($# != 0)); then
        echo "usage: iroh-pilot-deploy (takes no arguments)" >&2
        exit 2
      fi

      export DEPLOY_SOURCE_REV=${lib.escapeShellArg sourceRev}
      deploy iroh-relay
      systemctl enable --now iroh-relay.service
      deploy iroh-dns-server
      systemctl enable --now iroh-dns-server.service
    '';
  };
in
{
  # The registered systemd units run as separate, non-login accounts.
  users.groups.iroh-relay = { };
  users.users.iroh-relay = {
    isSystemUser = true;
    group = "iroh-relay";
    home = "/var/lib/iroh-relay";
    createHome = true;
  };
  users.groups.iroh-dns-server = { };
  users.users.iroh-dns-server = {
    isSystemUser = true;
    group = "iroh-dns-server";
    home = "/var/lib/iroh-dns-server";
    createHome = true;
  };

  # On-demand, fixed-target activation through the existing deploy
  # registry. The caller may start this unit via the matching start-only
  # Polkit rule; no sudo shell or caller-controlled command is exposed.
  systemd.services.iroh-pilot-deploy = {
    description = "Deploy the self-hosted iroh relay and pkarr/DNS pilot";
    after = [ "network-online.target" ];
    wants = [ "network-online.target" ];
    serviceConfig = {
      Type = "oneshot";
      ExecStart = "${activation}/bin/iroh-pilot-deploy";
      WorkingDirectory = "/";
      Environment = [ "HOME=/root" ];
      TimeoutStartSec = "45min";
    };
  };

  security.polkit.extraConfig = lib.mkAfter ''
    polkit.addRule(function (action, subject) {
      if (
        action.id == "org.freedesktop.systemd1.manage-units" &&
        action.lookup("unit") == "iroh-pilot-deploy.service" &&
        action.lookup("verb") == "start" &&
        subject.user == "user"
      ) {
        return polkit.Result.YES;
      }
    });
  '';
}
