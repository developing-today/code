#!/usr/bin/env bash
# follow-main-timer.test.sh — the laptop NixOS rectifier runs after pin
# updates inside the recorded daily maintenance window.
# Oracle: NixOS evaluates the amd timer to the daily calendar fields, and
# the schedule registry records the same service, gates, and rollback path.
# Arguments: none.
if (($# != 0)); then
  echo "usage: follow-main-timer.test.sh (takes no arguments)" >&2
  exit 2
fi
set -euo pipefail

repo_root="$(git rev-parse --show-toplevel)"
timer_expr='let
  flake = builtins.getFlake (builtins.getEnv "PWD");
  timer = flake.nixosConfigurations.amd.config.systemd.timers.pm-stack-follow-main;
in {
  description = timer.description;
  wantedBy = timer.wantedBy;
  timerConfig = timer.timerConfig;
}'
timer="$(cd "$repo_root" && NIXPKGS_ALLOW_UNFREE=1 nix eval --json --impure \
  --extra-experimental-features 'nix-command flakes' --expr "$timer_expr")"

jq -e '
  .description == "Gated daily NixOS rebuild from reviewed main"
  and .wantedBy == ["timers.target"]
  and .timerConfig.OnCalendar == "*-*-* 05:00:00"
  and .timerConfig.OnBootSec == "15min"
  and .timerConfig.AccuracySec == "1min"
  and .timerConfig.RandomizedDelaySec == "5min"
  and .timerConfig.Persistent == true
  and .timerConfig.Unit == "agent-rebuild-switch.service"
' <<<"$timer" >/dev/null
grep -Fq '`pm-stack-follow-main.timer`' "$repo_root/doc/fleet-schedule-registry.md"
grep -Fq '04:00–06:00 America/Chicago' "$repo_root/doc/fleet-schedule-registry.md"
grep -Fq 'active interactive session' "$repo_root/doc/fleet-schedule-registry.md"
# The registry records the latest live firing date, which changes over time.
# Assert the durable state instead of pinning the incident date from one run.
grep -Fq 'active on amd;' "$repo_root/doc/fleet-schedule-registry.md"
grep -Fq 'firing deferred for an active interactive session; generation unchanged' "$repo_root/doc/fleet-schedule-registry.md"

echo "PM follow-main timer NixOS evaluation passed."
