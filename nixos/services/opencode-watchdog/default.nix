# opencode-watchdog — dark-port watchdog for the standing OpenCode
# server (developing-today/code#7780).
#
# The failure this guards (2026-11-08, laptop `amd`): opencode.service's
# main process exited, systemd's Restart=on-failure restarted it once,
# and the replacement exited with status 0 after 731 ms without ever
# listening — a clean exit, so systemd made no further attempt. Port
# 13420 stayed dark and service-prod.json stayed absent for ~15
# minutes until a human-path manual start; nothing alerted.
#
# Why not Restart=always in the unit itself: the fork module
# (developing-today-forks/opencode, nix/modules) chose on-failure
# deliberately — the service lifecycle hands a running server over to
# a successor during upgrades and the old process then exits cleanly;
# a restart-on-success policy would immediately spawn a second server
# racing the successor for the port. This watchdog preserves that
# semantics and closes only the stuck-dark hole:
#
#   serving(port) OR active(unit)          -> healthy, forget darkness
#   dark for less than graceSeconds        -> wait (restart/handover
#                                             windows are legitimately
#                                             dark for a few seconds)
#
# Build identity (code#8255): the dark-port probe cannot see a WRONG
# build holding the port — on 2026-11-10 the port served a
# two-generations-old build for ~2 days while generation switches
# reported success, because a service-mode starter silently defers to
# any registered incumbent. So when the unit is active, the watchdog
# also compares the build the registered service reports (/api/info)
# against the build baked into this watchdog's own generation (its
# sibling opencode package). A mismatch is NOT auto-repaired — the
# watchdog never restarts a serving unit (the handover semantics
# above); it alerts on the same surface as the dark case (this unit
# exits 1 until a healthy run) once the mismatch has held for the
# grace window, and the switch procedure performs the replacement.
# Test hooks: OPENCODE_WATCHDOG_EXPECTED_VERSION /
# OPENCODE_WATCHDOG_REGISTRATION_FILE override the baked values.
#   dark continuously >= graceSeconds      -> alert (journal, and this
#                                             unit exits 1 so it shows
#                                             as failed until the next
#                                             healthy run — the same
#                                             alert surface the seating
#                                             guard relies on) and
#                                             `systemctl --user start`
#                                             the unit
#
# The probe is the oracle: "serving" means a TCP connect to
# 127.0.0.1:<port> succeeds. A handover successor serving the port
# makes the watchdog healthy regardless of the unit's state, so the
# watchdog can never race a handover.
#
# Runtime provider-switchboard guard (code#23590): whenever the port
# responds, compare GET /api/provider with the tracked config's
# disabled_providers. A disabled provider in the live list fails this same
# timer service; the alert is visible in its journal and failed-unit status.
# The check runs only after the port accepts connections. Inconclusive HTTP
# probes use the watchdog grace window; only sustained probe failure alerts,
# while a confirmed disabled provider fails immediately.
# Test hooks (used by the module's verification, harmless in
# production): OPENCODE_WATCHDOG_UNIT / OPENCODE_WATCHDOG_PORT /
# OPENCODE_WATCHDOG_GRACE_SECONDS / OPENCODE_WATCHDOG_STATE_DIR
# override the baked values.
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.services.opencode-watchdog;
  home = "/home/${cfg.user}";
  repo = "${home}/git/code";
  registrationFile = "\${XDG_STATE_HOME:-\$HOME/.local/state}/opencode/service-${cfg.channel}.json";
  watchdog = pkgs.writeShellApplication {
    name = "opencode-watchdog";
    runtimeInputs = [
      pkgs.systemd
      pkgs.curl
      pkgs.jq
      pkgs.nodejs_24
    ];
    text = ''
      unit="''${OPENCODE_WATCHDOG_UNIT:-opencode.service}"
      port="''${OPENCODE_WATCHDOG_PORT:-${toString cfg.port}}"
      grace="''${OPENCODE_WATCHDOG_GRACE_SECONDS:-${toString cfg.graceSeconds}}"
      state_dir="''${OPENCODE_WATCHDOG_STATE_DIR:-''${XDG_STATE_HOME:-$HOME/.local/state}/opencode-watchdog}"
      stamp="$state_dir/first-dark-epoch"
      expected="''${OPENCODE_WATCHDOG_EXPECTED_VERSION:-${cfg.expectedVersion}}"
      registration="''${OPENCODE_WATCHDOG_REGISTRATION_FILE:-${registrationFile}}"
      mismatch_stamp="$state_dir/first-mismatch-epoch"
      provider_probe_stamp="$state_dir/first-provider-probe-error-epoch"

      # Build identity (code#8255): when the unit is active, the
      # registered service must report the unit's build. A mismatch
      # held past the grace window alerts (exit 1) but never restarts:
      # replacement is the switch procedure's deliberate act. An
      # unreadable registration or probe is not evidence — only a
      # positively different version counts.
      if [ -n "$expected" ] && systemctl --user is-active --quiet "$unit"; then
        password="$(jq -r '.password // empty' "$registration" 2>/dev/null || true)"
        reported=""
        if [ -n "$password" ]; then
          reported="$(curl -fsS -m 5 -u "opencode:$password" "http://127.0.0.1:$port/api/info" 2>/dev/null | jq -r '.version // empty' 2>/dev/null || true)"
        fi
        if [ -n "$reported" ] && [ "$reported" != "$expected" ]; then
          mkdir -p "$state_dir"
          now="$(date +%s)"
          first=""
          if [ -f "$mismatch_stamp" ]; then
            first="$(cat "$mismatch_stamp")"
          fi
          case "$first" in
            "" | *[!0-9]*)
              printf '%s\n' "$now" >"$mismatch_stamp"
              echo "opencode-watchdog: registered service reports build '$reported' but $unit runs '$expected'; grace window (${toString cfg.graceSeconds}s default) started (code#8255)" >&2
              ;;
            *)
              held_for=$((now - first))
              if [ "$held_for" -ge "$grace" ]; then
                echo "opencode-watchdog: ALERT: port $port is held by build '$reported' while $unit runs '$expected' for ''${held_for}s (>= ''${grace}s grace) — run the switch procedure to hand the port over (code#8255)" >&2
                exit 1
              fi
              ;;
          esac
        else
          rm -f "$mismatch_stamp"
        fi
      fi

      serving() {
        (exec 3<>"/dev/tcp/127.0.0.1/$port") 2>/dev/null
      }

      if systemctl --user is-active --quiet "$unit" || serving; then
        rm -f "$stamp"
        if serving; then
          export OPENCODE_SERVER_PASSWORD="$(jq -r '.password // empty' "$registration" 2>/dev/null || true)"
          if provider_output="$(node "${repo}/bin/check-opencode-provider-switchboard.mjs" \
            --config "${repo}/.opencode/opencode.jsonc" \
            --url "http://127.0.0.1:$port/api/provider" 2>&1)"; then
            rm -f "$provider_probe_stamp"
            printf '%s\n' "$provider_output"
          else
            provider_status=$?
            if [ "$provider_status" -eq 1 ]; then
              rm -f "$provider_probe_stamp"
              printf '%s\n' "$provider_output" >&2
              exit 1
            fi
            if [ "$provider_status" -ne 3 ]; then
              rm -f "$provider_probe_stamp"
              printf '%s\n' "$provider_output" >&2
              exit "$provider_status"
            fi

            mkdir -p "$state_dir"
            now="$(date +%s)"
            first=""
            if [ -f "$provider_probe_stamp" ]; then
              first="$(cat "$provider_probe_stamp")"
            fi
            case "$first" in
              "" | *[!0-9]*)
                printf '%s\n' "$now" >"$provider_probe_stamp"
                echo "opencode-watchdog: provider API probe is inconclusive; grace window (${toString cfg.graceSeconds}s default) started: $provider_output" >&2
                exit 0
                ;;
            esac

            probe_for=$((now - first))
            if [ "$probe_for" -ge "$grace" ]; then
              echo "opencode-watchdog: ALERT: provider API probe has been inconclusive for ''${probe_for}s (>= ''${grace}s grace): $provider_output" >&2
              exit 1
            fi
          fi
        else
          rm -f "$provider_probe_stamp"
        fi
        exit 0
      fi

      # Dark: unit not active and nothing serving the port.
      rm -f "$provider_probe_stamp"
      mkdir -p "$state_dir"
      now="$(date +%s)"
      first=""
      if [ -f "$stamp" ]; then
        first="$(cat "$stamp")"
      fi
      case "$first" in
        "" | *[!0-9]*)
          printf '%s\n' "$now" >"$stamp"
          echo "opencode-watchdog: $unit inactive and port $port dark; grace window (${toString cfg.graceSeconds}s default) started" >&2
          exit 0
          ;;
      esac

      dark_for=$((now - first))
      if [ "$dark_for" -lt "$grace" ]; then
        exit 0
      fi

      echo "opencode-watchdog: ALERT: $unit has been inactive with port $port dark for ''${dark_for}s (>= ''${grace}s grace) — starting $unit (code#7780)" >&2
      rm -f "$stamp"
      systemctl --user start "$unit" || true
      exit 1
    '';
  };
in
{
  options.services.opencode-watchdog = {
    enable = lib.mkEnableOption "the OpenCode watchdog (dark-port recovery, build identity, and live disabled-provider drift assertion, code#7780/#8255/#23590)";

    user = lib.mkOption {
      type = lib.types.str;
      default = "user";
      description = "The user whose user unit opencode.service is watched.";
    };

    port = lib.mkOption {
      type = lib.types.port;
      default = 13420;
      description = "Port the standing OpenCode server must serve on 127.0.0.1.";
    };

    expectedVersion = lib.mkOption {
      type = lib.types.str;
      default = "";
      description = "The build version the registered service must report (code#8255). Set from the same package derivation as the unit's ExecStart in home/common. Empty disables the build-identity check.";
    };

    channel = lib.mkOption {
      type = lib.types.str;
      default = "prod";
      description = "Service channel whose registration file (service-<channel>.json) the build-identity check reads.";
    };

    graceSeconds = lib.mkOption {
      type = lib.types.ints.positive;
      default = 120;
      description = "How long the unit may stay inactive with a dark port before the watchdog alerts and restarts it. Covers systemd restart windows and lifecycle handovers, which are dark only for seconds.";
    };

    checkIntervalSeconds = lib.mkOption {
      type = lib.types.ints.positive;
      default = 60;
      description = "How often the watchdog timer runs.";
    };
  };

  config = lib.mkIf cfg.enable {
    home-manager.users.${cfg.user} = {
      systemd.user.services.opencode-watchdog = {
        Unit.Description = "OpenCode watchdog — dark-port recovery (code#7780), build identity (code#8255), and live disabled-provider drift guard (code#23590)";
        Service = {
          Type = "oneshot";
          TimeoutStartSec = 60;
          ExecStart = "${watchdog}/bin/opencode-watchdog";
        };
      };

      systemd.user.timers.opencode-watchdog = {
        Unit.Description = "Run the OpenCode watchdog every ${toString cfg.checkIntervalSeconds}s (code#7780)";
        Timer = {
          OnBootSec = "2min";
          OnUnitActiveSec = "${toString cfg.checkIntervalSeconds}s";
          Unit = "opencode-watchdog.service";
        };
        Install.WantedBy = [ "timers.target" ];
      };
    };
  };
}
