# Twice-weekly restore-drill schedule for the host data owned by this user
# (code#13744). The unit is gated on host.json so an uninitialized root is
# skipped by systemd and cannot be recorded as a successful drill.
{
  config,
  lib,
  inputs,
  system,
  ...
}:
let
  cfg = config.services.id-host-drill;
  idPackage = inputs.self.packages.${system}.id-web;
  defaultDataRoot = "${config.home.homeDirectory}/.local/share/id/host";
in
{
  options.services.id-host-drill = {
    enable = lib.mkEnableOption "the twice-weekly ID host restore drill";
    dataRoot = lib.mkOption {
      type = lib.types.str;
      default = defaultDataRoot;
      description = "Host data root passed to id host drill-all.";
    };
  };

  config = lib.mkIf cfg.enable {
    systemd.user.services.id-host-drill = {
      Unit = {
        Description = "Run restore drills for every registered ID world";
        ConditionPathExists = "${cfg.dataRoot}/host.json";
      };
      Service = {
        Type = "oneshot";
        ExecStart = "${idPackage}/bin/id host drill-all ${cfg.dataRoot}";
      };
    };

    systemd.user.timers.id-host-drill = {
      Unit.Description = "Run ID host restore drills twice weekly";
      Timer = {
        OnCalendar = "Mon,Thu *-*-* 03:00:00";
        Persistent = true;
        RandomizedDelaySec = "15m";
      };
      Install.WantedBy = [ "timers.target" ];
    };
  };
}
