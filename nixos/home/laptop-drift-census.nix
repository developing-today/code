# Laptop-local plane for the daily drift census (#14134 U1).
# The hosted workflow cannot observe the laptop's running generation, so
# this Home Manager timer reports that plane from the machine itself.
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.services.laptop-drift-census;
  home = config.home.homeDirectory;
  censusScript = ../../scripts/drift-census.py;
  reportScript = ../../scripts/fleet/drift-census-report.py;
  runner = pkgs.writeShellApplication {
    name = "laptop-drift-census";
    runtimeInputs = [
      pkgs.python3
      cfg.fleetPackage
    ];
    text = ''
      # Command line: no arguments.
      if (($# != 0)); then
        printf 'Unknown argument: %q\n' "$1" >&2
        printf 'Usage: %s\n' "$0" >&2
        exit 2
      fi

      report="$(python3 -I ${censusScript} \
        --plane laptop --root "${home}/git/code" --format json)"
      body="$(printf '%s\n' "$report" | \
        python3 -I ${reportScript} --report -)"
      if [[ -z "$body" ]]; then
        echo "laptop drift census converged; no issue comment needed"
        exit 0
      fi

      fleet gh issue comment 14134 --body "$body"
      echo "laptop drift census report filed on #14134"
    '';
  };
in
{
  options.services.laptop-drift-census = {
    enable = lib.mkEnableOption "the laptop-local daily drift census";

    fleetPackage = lib.mkOption {
      type = lib.types.package;
      default = pkgs.callPackage ../../pkgs/fleet { doCheck = false; };
      description = "Fleet package used to file non-converged census findings.";
    };
  };

  config = lib.mkIf cfg.enable {
    home.packages = [ runner ];

    systemd.user.services.laptop-drift-census = {
      Unit = {
        Description = "Daily laptop drift census (#14134 U1)";
        After = [
          "network-online.target"
          "secrets-broker.service"
        ];
        Wants = [
          "network-online.target"
          "secrets-broker.service"
        ];
      };
      Service = {
        Type = "oneshot";
        ExecStart = "${runner}/bin/laptop-drift-census";
        WorkingDirectory = home;
      };
    };

    systemd.user.timers.laptop-drift-census = {
      Unit.Description = "Run the laptop drift census daily after rebuild gates";
      Timer = {
        OnCalendar = "*-*-* 07:30:00";
        Persistent = true;
        RandomizedDelaySec = "10m";
      };
      Install.WantedBy = [ "timers.target" ];
    };
  };
}
