# Daily producer for the Fleet lane-share artifact (#1657).
#
# The broker derives the document from terminal task history. Keep the
# daily report fresh before the morning readout, with an eight-day window
# so it includes the rolling seven-day share and today's reconciliation.
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.services.lane-share-daily;
  inherit (cfg) fleetPackage;
  home = config.home.homeDirectory;
in
{
  options.services.lane-share-daily = {
    enable = lib.mkEnableOption "the daily Fleet lane-share artifact producer (code#1657)";
    fleetPackage = lib.mkOption {
      type = lib.types.package;
      default = pkgs.callPackage ../../pkgs/fleet { doCheck = false; };
      description = "Fleet package used by the lane-share artifact producer.";
    };
  };

  config = lib.mkIf cfg.enable {
    systemd.user.services.lane-share-daily = {
      Unit = {
        Description = "Produce the daily Fleet lane-share report (#1657)";
        After = [
          "network-online.target"
          "queue-broker.service"
        ];
        Wants = [ "network-online.target" ];
      };
      Service = {
        Type = "oneshot";
        ExecStart = "${fleetPackage}/bin/fleet queue lane-share --days 8 --out %h/workspace/goals/keep-the-four-repos-healthy/hidden_files/lane-share.json";
        WorkingDirectory = home;
        TimeoutStartSec = "5m";
      };
    };

    systemd.user.timers.lane-share-daily = {
      Unit.Description = "Produce the lane-share report before the morning readout";
      Timer = {
        OnCalendar = "*-*-* 05:50:00";
        Persistent = true;
        Unit = "lane-share-daily.service";
      };
      Install.WantedBy = [ "timers.target" ];
    };
  };
}
