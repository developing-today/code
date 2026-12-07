#!/usr/bin/env bash
# Configuration oracle for the amd host restore-drill schedule (code#13744).
# It evaluates the rendered Home Manager units, not a duplicated Nix model:
# the expected command uses the configurable host root, the service is guarded
# by host.json, and the user timer has the exact calendar/persistence/jitter
# contract. Running under Home Manager's user systemd tree proves user scope.
set -euo pipefail

if [[ $# -ne 0 ]]; then
  printf 'Usage: %s\n' "$0" >&2
  exit 2
fi

flake_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
flake='.#nixosConfigurations.amd.config.home-manager.users.user.systemd.user'
fail() {
  printf 'FAIL: %s\n' "$1" >&2
  exit 1
}
read_attr() {
  nix eval --raw "$flake$1"
}
read_exec_start() {
  nix eval --json "$flake.services.id-host-drill.Service.ExecStart" |
    jq -r 'if type == "array" then join(" ") else . end'
}

cd "$flake_root"

exec_start="$(read_exec_start)" || fail 'amd user service id-host-drill is missing'
[[ "$exec_start" == *'/bin/id host drill-all /home/user/.local/share/id/host' ]] ||
  fail "service command does not invoke id host drill-all with the default data root: $exec_start"

condition="$(read_attr '.services.id-host-drill.Unit.ConditionPathExists')" ||
  fail 'service host.json path condition is missing'
[[ "$condition" == '/home/user/.local/share/id/host/host.json' ]] ||
  fail "service path guard expected default host.json, got: $condition"

# Persistent is a Boolean: `nix eval --raw` cannot coerce it to a string
# ("cannot coerce a Boolean to a string: true", run 47798787233), so it is
# read as JSON below; the string settings keep using --raw.
calendar="$(read_attr '.timers.id-host-drill.Timer.OnCalendar')" ||
  fail 'amd user timer id-host-drill is missing'
[[ "$calendar" == 'Mon,Thu *-*-* 03:00:00' ]] ||
  fail "timer calendar mismatch: $calendar"

persistent="$(nix eval --json "$flake.timers.id-host-drill.Timer.Persistent")" ||
  fail 'timer persistence setting is missing'
[[ "$persistent" == 'true' ]] || fail "timer Persistent expected true, got: $persistent"

jitter="$(read_attr '.timers.id-host-drill.Timer.RandomizedDelaySec')" ||
  fail 'timer randomized delay is missing'
[[ "$jitter" == '15m' ]] || fail "timer jitter expected 15m, got: $jitter"

printf 'ok - amd user service invokes id host drill-all with the configured default root\n'
printf 'ok - service skips uninitialized roots without host.json\n'
printf 'ok - user timer calendar, persistence, and randomized delay match the recorded cadence\n'
