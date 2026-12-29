#!/usr/bin/env bash
# laptop-drift-census.test.sh — the laptop reports its own pinned-vs-running
# generation after the daily gated rebuild window.
# Oracle: Nix evaluates the declared Home Manager timer and service to the
# exact schedule and command, and the registry records the same schedule.
# Arguments: none.
if (($# != 0)); then
  echo "usage: laptop-drift-census.test.sh (takes no arguments)" >&2
  exit 2
fi
set -euo pipefail

repo_root="$(git rev-parse --show-toplevel)"
timer_expr='let
  flake = builtins.getFlake (builtins.getEnv "PWD");
  user = flake.nixosConfigurations.amd.config.home-manager.users.user;
  service = user.systemd.user.services.laptop-drift-census;
  timer = user.systemd.user.timers.laptop-drift-census;
in {
  serviceDescription = service.Unit.Description;
  serviceType = service.Service.Type;
  serviceExecStart = service.Service.ExecStart;
  timerDescription = timer.Unit.Description;
  wantedBy = timer.Install.WantedBy;
  timerConfig = timer.Timer;
}'
timer="$(cd "$repo_root" && NIXPKGS_ALLOW_UNFREE=1 nix eval --json --impure \
  --extra-experimental-features 'nix-command flakes' --expr "$timer_expr")"

jq -e '
  .serviceDescription == "Daily laptop drift census (#14134 U1)"
  and .serviceType == "oneshot"
  and (.serviceExecStart | tostring | contains("laptop-drift-census"))
  and .timerDescription == "Run the laptop drift census daily after rebuild gates"
  and .wantedBy == ["timers.target"]
  and .timerConfig.OnCalendar == "*-*-* 07:30:00"
  and .timerConfig.Persistent == true
  and .timerConfig.RandomizedDelaySec == "10m"
' <<<"$timer" >/dev/null
grep -Fq '`laptop-drift-census.timer`' "$repo_root/doc/fleet-schedule-registry.md"
grep -Fq '`OnCalendar=*-*-* 07:30:00`' "$repo_root/doc/fleet-schedule-registry.md"
grep -Fq '# Command line: no arguments.' "$repo_root/nixos/home/laptop-drift-census.nix"
grep -Fq 'censusScript = ../../scripts/drift-census.py' "$repo_root/nixos/home/laptop-drift-census.nix"
grep -Fq -- '--plane laptop --root' "$repo_root/nixos/home/laptop-drift-census.nix"
grep -Fq 'fleet gh issue comment 14134' "$repo_root/nixos/home/laptop-drift-census.nix"

echo "Laptop drift census timer NixOS evaluation passed."
