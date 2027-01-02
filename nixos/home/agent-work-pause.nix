# AMD-only owner-requested pause of automated agent work (2027-01-02).
# Existing task definitions are retained; infrastructure, backups, desktop
# startup and health-only checks remain enabled. Removing this module does
# not silently re-enable work timers or tasks.
{ lib, pkgs, ... }:
let
  marker = ".config/fleet/agent-work-paused";
  heldUnits = [
    "agy-lane-keeper.timer"
    "agy-lane-keeper.service"
    "codex-fleet-lane@.service"
    "opencode-quota-freshness-summary.timer"
    "opencode-quota-freshness-summary.service"
    "conductor-silence.timer"
    "scheduled-history.timer"
  ];
  guardFiles = lib.listToAttrs (
    map (unit: {
      name = ".config/systemd/user/${unit}.d/99-agent-work-paused.conf";
      value.text = ''
        [Unit]
        ConditionPathExists=!%h/${marker}
      '';
    }) heldUnits
  );
in
{
  home-manager.users.user = {
    home.file = guardFiles // {
      "${marker}".text = "Owner-requested pause of automated agent work. Health/startup unchanged.\n";
    };

    # OpenChamber stores enabled schedule flags in its own persistent data.
    # Reconcile that state once on login/switch, after the service starts.
    # This is a bounded one-shot guard, not a scheduled model invocation.
    systemd.user.services.openchamber-agent-work-pause = {
      Unit = {
        Description = "Keep OpenChamber scheduled agent work paused";
        After = [ "openchamber.service" ];
        Wants = [ "openchamber.service" ];
        ConditionPathExists = "%h/${marker}";
      };
      Service = {
        Type = "oneshot";
        RemainAfterExit = true;
        TimeoutStartSec = 180;
        Environment = "PATH=${
          lib.makeBinPath [
            pkgs.coreutils
            pkgs.jq
          ]
        }:/run/current-system/sw/bin";
        ExecStart = "${pkgs.bash}/bin/bash ${./agent-work-pause-openchamber.sh} /run/current-system/sw/bin/openchamber";
      };
      Install.WantedBy = [ "default.target" ];
    };
  };
}
