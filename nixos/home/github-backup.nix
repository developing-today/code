# github-backup — the GitHub estate mirror system's laptop timers
# (developing-today/code#3215): drain the Worker webhook queue every
# 5 minutes, fetch all mirrors daily, and reconcile weekly.
# The hosted publisher owns the four critical Drive cold bundles.
# A laptop Drive fallback may be explicitly enabled during a deliberate
# switchover; it is not another scheduled writer by default. The wider
# repository inventory continues to be mirrored locally.
#
# Home-manager module: imported by the amd host config
# (nixos/hosts/default.nix) with services.github-backup.enable = true.
#
# Folded into the flake 2026-11-01 (developing-today/code#3720):
# until now these units were plain files in ~/.config/systemd/user
# installed by infra/github-backup's installer. Currently declares
# the three core timers (drain, fetch, reconcile); note that
# github-backup-drain uses OnBootSec=3min + OnUnitActiveSec=5min
# here (vs OnCalendar=*:0/5 + OnBootSec=3min in
# infra/github-backup/systemd/github-backup-drain.timer), and the
# newer mirror/rehost/freshness timers (code#8584) in
# infra/github-backup/systemd/ are not yet folded into this module.
# The scripts stay in
# this repo and run from the primary checkout (~/git/code), per the
# fleet-feed-collector precedent. The drain wrapper
# (infra/github-backup/systemd/drain-wrapper.sh) sources the Worker
# URL + bearer from Bitwarden by name at runtime, so the units need
# no Environment of their own.
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.services.github-backup;
  home = config.home.homeDirectory;
  infra = "${home}/git/code/infra/github-backup";
  netService = description: execStart: {
    Unit = {
      Description = description;
      After = [ "network-online.target" ];
      Wants = [ "network-online.target" ];
    };
    Service = {
      Type = "oneshot";
      ExecStart = execStart;
    };
  };
in
{
  options.services.github-backup = {
    enable = lib.mkEnableOption "the github-backup local mirror timers (drain, fetch, reconcile)";
    driveFallback = lib.mkEnableOption "the laptop publisher for the four critical Drive bundles, as an explicit fallback for the hosted publisher";
  };

  config = lib.mkIf cfg.enable {
    systemd.user.services = {
      github-backup-drain = netService "github-backup: drain webhook queue from the Worker and fetch" "${infra}/systemd/drain-wrapper.sh";
      github-backup-fetch = netService "github-backup: daily fetch of all mirrors" "${pkgs.python3}/bin/python3 ${infra}/bin/fetch_mirrors.py";
      github-backup-reconcile = netService "github-backup: weekly reconciliation sweep" "${pkgs.python3}/bin/python3 ${infra}/bin/reconcile.py";
      github-backup-drive = lib.mkIf cfg.driveFallback (
        netService "github-backup: verify and upload four critical cold bundles to Google Drive" "${pkgs.bash}/bin/bash ${infra}/systemd/run-drive.sh"
      );
    };

    systemd.user.timers = {
      github-backup-drain = {
        Unit.Description = "github-backup queue drain (every 5 min)";
        Timer = {
          OnBootSec = "3min";
          OnUnitActiveSec = "5min";
          Persistent = true;
        };
        Install.WantedBy = [ "timers.target" ];
      };
      github-backup-fetch = {
        Unit.Description = "github-backup fetch (daily)";
        Timer = {
          OnCalendar = "daily";
          Persistent = true;
          RandomizedDelaySec = "30m";
        };
        Install.WantedBy = [ "timers.target" ];
      };
      github-backup-reconcile = {
        Unit.Description = "github-backup reconcile (weekly)";
        Timer = {
          OnCalendar = "weekly";
          Persistent = true;
          RandomizedDelaySec = "2h";
        };
        Install.WantedBy = [ "timers.target" ];
      };
      github-backup-drive = lib.mkIf cfg.driveFallback {
        Unit.Description = "github-backup verified Drive bundles (daily)";
        Timer = {
          OnCalendar = "*-*-* 02:30:00";
          Persistent = true;
          RandomizedDelaySec = "30m";
        };
        Install.WantedBy = [ "timers.target" ];
      };
    };
  };
}
