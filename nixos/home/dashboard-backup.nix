# dashboard-backup — the daily dashboard/orchestration data
# backup, laptop leg (developing-today/code#1459). Script:
# ./dashboard-backup.sh, vendored in this flake and packaged below
# (2026-11-03, mirroring laptop-backups.nix's pm-dashboard-backup);
# it previously lived at ~/tools/dashboard-backup.sh, maintained by
# its author there — the vendored copy is now the source of record
# and carries the 2026-11-03 dataset (the relocated aggregator
# runtime files: events.json, views.json, coverage-snapshot.json,
# aa-last-good.json, charge-inputs/).
#
# Home-manager module: imported by the amd host config
# (nixos/hosts/default.nix) with services.dashboard-backup.enable = false
# since developing-today/code#21059 (option A).
#
# Folded into the flake 2026-11-01 (developing-today/code#3720):
# until then the units were plain files in ~/.config/systemd/user.
#
# Superseded by pm-dashboard-backup (nixos/home/laptop-backups.nix,
# code#1516): consolidated under code#21059 (#21725) after folding
# meta-quota-export journal coverage into pm-dashboard-backup.sh so
# both jobs no longer write overlapping 04:30 archives.
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.services.dashboard-backup;
  dashboardPkg = pkgs.writeShellScriptBin "dashboard-backup" (
    builtins.readFile ./dashboard-backup.sh
  );
  servicePath = lib.makeBinPath [
    pkgs.coreutils
    pkgs.findutils
    pkgs.gnutar
    pkgs.zstd
    pkgs.python3
    pkgs.systemd
  ];
in
{
  options.services.dashboard-backup = {
    enable = lib.mkEnableOption "the daily dashboard backup, laptop leg (code#1459)";
  };

  config = lib.mkIf cfg.enable {
    systemd.user.services.dashboard-backup = {
      Unit.Description = "Daily dashboard/orchestration data backup (laptop leg, code#1459)";
      Service = {
        Type = "oneshot";
        ExecStart = "${dashboardPkg}/bin/dashboard-backup";
        Environment = "PATH=${servicePath}";
      };
    };

    systemd.user.timers.dashboard-backup = {
      Unit.Description = "Run dashboard backup daily ~04:30 local (code#1459)";
      Timer = {
        OnCalendar = "*-*-* 04:30:00";
        Persistent = true;
        Unit = "dashboard-backup.service";
      };
      Install.WantedBy = [ "timers.target" ];
    };
  };
}
