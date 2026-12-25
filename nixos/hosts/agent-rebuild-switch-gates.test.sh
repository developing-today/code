#!/usr/bin/env bash
# agent-rebuild-switch-gates.test.sh — rebuild gate transition oracles.
# Oracles: pre-switch failures keep the old generation, a healthy path
# builds/checks/switches/probes, post-switch probe failure rolls back, an
# inactive non-lingering user manager is not a required health probe, and an
# active local interactive session defers without building.
# Arguments: none.
if (($# != 0)); then
  echo "usage: agent-rebuild-switch-gates.test.sh (takes no arguments)" >&2
  exit 2
fi
set -euo pipefail

repo_root="$(git rev-parse --show-toplevel)"
source "$repo_root/nixos/hosts/agent-rebuild-switch-gates.sh"

CALLS=()
MESSAGES=()
FLAKE_REFS=()
LOCKED_REV=0123456789abcdef0123456789abcdef01234567
METADATA_STATUS=0
TEST_TIME=0500
ACTIVE_SESSION=no
LOGINCTL_FAIL=no
BUILD_STATUS=0
DRY_STATUS=0
SWITCH_STATUS=0
SWITCH_CHANGES_GENERATION=yes
ROLLBACK_STATUS=0
FAILED_HEALTH_UNIT=
INACTIVE_HEALTH_UNIT=
CURRENT_SYSTEM=/nix/store/old-system
OLD_SYSTEM=/nix/store/old-system

say() { MESSAGES+=("$*"); }
run_logged() { "$@"; }
GUARD_STATUS=0
GUARD_CHECKS=0
agent_rebuild_override_guard() {
  GUARD_CHECKS=$((GUARD_CHECKS + 1))
  if [[ $GUARD_STATUS == late && $GUARD_CHECKS == 1 ]]; then return 0; fi
  [[ $GUARD_STATUS == 0 ]]
}
# Fail the first $(cat $METADATA_FAILURES_FILE) resolves, then answer.
# A file, not a variable: nix runs in a pipeline subshell.
METADATA_FAILURES_FILE="$(mktemp)"
trap 'rm -f "$METADATA_FAILURES_FILE" "$METADATA_FAILURES_FILE.calls"' EXIT
echo 0 >"$METADATA_FAILURES_FILE"
nix() {
  [[ $* == "flake metadata --json --refresh github:developing-today/code/main" ]] || return 2
  local left
  left="$(cat "$METADATA_FAILURES_FILE")"
  echo resolve >>"$METADATA_FAILURES_FILE.calls"
  if ((left > 0)); then
    echo $((left - 1)) >"$METADATA_FAILURES_FILE"
    return 1
  fi
  printf '{"locked":{"rev":"%s"}}\n' "$LOCKED_REV"
  return "$METADATA_STATUS"
}
SLEEPS=0
sleep() { SLEEPS=$((SLEEPS + 1)); }
jq() {
  [[ $* == "-er .locked.rev" ]] || return 2
  while IFS= read -r _; do :; done
  printf '%s\n' "$LOCKED_REV"
}
date() {
  [[ $1 == +%H%M ]] || return 2
  printf '%s\n' "$TEST_TIME"
}

loginctl() {
  [[ $LOGINCTL_FAIL != yes ]] || return 1
  case "$1" in
  list-sessions)
    if [[ $ACTIVE_SESSION == yes ]]; then
      printf '8 1000 user seat0 62083 user tty2 no -\n'
    elif [[ $ACTIVE_SESSION == remote ]]; then
      printf '24 1000 user - 1586194 user tty yes -\n'
    elif [[ $ACTIVE_SESSION == manager ]]; then
      printf '1 1000 user - 1441 manager - no -\n'
    fi
    ;;
  show-session)
    if [[ $ACTIVE_SESSION == yes ]]; then
      printf 'Active=yes\nRemote=no\nType=wayland\nClass=user\n'
    elif [[ $ACTIVE_SESSION == remote ]]; then
      printf 'Active=yes\nRemote=yes\nType=tty\nClass=user\n'
    else
      printf 'Active=yes\nRemote=no\nType=unspecified\nClass=user\n'
    fi
    ;;
  *) return 2 ;;
  esac
}

readlink() {
  [[ $1 == -f && $2 == /run/current-system ]] || return 2
  printf '%s\n' "$CURRENT_SYSTEM"
}

nixos-rebuild() {
  case "$1" in
  build)
    CALLS+=(build)
    FLAKE_REFS+=("$4")
    return "$BUILD_STATUS"
    ;;
  dry-activate)
    CALLS+=(dry-activate)
    FLAKE_REFS+=("$4")
    return "$DRY_STATUS"
    ;;
  switch)
    if [[ ${2:-} == --rollback ]]; then
      CALLS+=(rollback)
      CURRENT_SYSTEM="$OLD_SYSTEM"
      return "$ROLLBACK_STATUS"
    fi
    CALLS+=(switch)
    FLAKE_REFS+=("$4")
    if [[ $SWITCH_CHANGES_GENERATION == yes ]]; then
      CURRENT_SYSTEM=/nix/store/new-system
    fi
    return "$SWITCH_STATUS"
    ;;
  *) return 2 ;;
  esac
}

systemctl() {
  [[ $1 == is-active && $2 == --quiet ]] || return 2
  CALLS+=("health:$3")
  [[ -z $FAILED_HEALTH_UNIT || $3 != "$FAILED_HEALTH_UNIT" ]] &&
    [[ -z $INACTIVE_HEALTH_UNIT || $3 != "$INACTIVE_HEALTH_UNIT" ]]
}

reset_case() {
  GUARD_STATUS=0
  GUARD_CHECKS=0
  CALLS=()
  MESSAGES=()
  FLAKE_REFS=()
  METADATA_STATUS=0
  TEST_TIME=0500
  ACTIVE_SESSION=no
  LOGINCTL_FAIL=no
  BUILD_STATUS=0
  DRY_STATUS=0
  SWITCH_STATUS=0
  SWITCH_CHANGES_GENERATION=yes
  ROLLBACK_STATUS=0
  FAILED_HEALTH_UNIT=
  INACTIVE_HEALTH_UNIT=
  CURRENT_SYSTEM=/nix/store/old-system
}

has_call() {
  local wanted="$1" call
  for call in "${CALLS[@]}"; do
    [[ $call == "$wanted" ]] && return 0
  done
  return 1
}

has_message() {
  local wanted="$1" message
  for message in "${MESSAGES[@]}"; do
    [[ $message == *"$wanted"* ]] && return 0
  done
  return 1
}

fail() {
  echo "FAIL: $*" >&2
  exit 1
}

for guard_status in 1 late; do
  reset_case
  GUARD_STATUS=$guard_status
  if agent_rebuild_run github:developing-today/code/main; then
    fail 'override hold must fail the forward run'
  fi
  ! has_call switch || fail 'override hold reached forward switch'
  [[ $CURRENT_SYSTEM == "$OLD_SYSTEM" ]] || fail 'override hold changed generation'
  if [[ $guard_status == 1 ]]; then
    ! has_call build || fail 'initial override hold reached build'
  else
    has_call dry-activate || fail 'late override oracle did not reach dry activation'
  fi
  has_message 'override ledger' || fail 'override hold missing report'
done
echo 'PASS: override holds before build and immediately before forward activation'

reset_case
BUILD_STATUS=1
if agent_rebuild_run github:developing-today/code/main; then
  fail 'pre-switch build failure should fail the run'
fi
[[ $CURRENT_SYSTEM == "$OLD_SYSTEM" ]] || fail 'pre-switch build failure changed the generation'
has_call build || fail 'build failure oracle did not observe build'
! has_call dry-activate || fail 'dry activation ran after build failure'
! has_call switch || fail 'switch ran after build failure'
echo 'PASS: pre-switch build failure keeps the running generation'

reset_case
METADATA_STATUS=1
if agent_rebuild_run github:developing-today/code/main; then
  fail 'metadata failure should fail the run'
fi
[[ $CURRENT_SYSTEM == "$OLD_SYSTEM" ]] || fail 'metadata failure changed the generation'
! has_call build || fail 'build ran without a resolved revision'
has_message 'could not resolve a full main revision' || fail 'revision failure was not reported'
echo 'PASS: unresolved main revision leaves the running generation untouched'

reset_case
echo 2 >"$METADATA_FAILURES_FILE"
rm -f "$METADATA_FAILURES_FILE.calls"
SLEEPS=0
agent_rebuild_run github:developing-today/code/main || fail 'two failed resolves then a good one should switch'
[[ $(wc -l <"$METADATA_FAILURES_FILE.calls") == 3 ]] || fail 'expected three resolve attempts'
((SLEEPS == 2)) || fail "expected two retry waits, got $SLEEPS"
has_call build || fail 'build did not run after the resolve recovered'
has_message 'attempt 2 of 3' || fail 'retry was not reported'
echo 'PASS: a cut-off resolve of main is retried before the run gives up'

reset_case
echo 5 >"$METADATA_FAILURES_FILE"
rm -f "$METADATA_FAILURES_FILE.calls"
if agent_rebuild_run github:developing-today/code/main; then
  fail 'three failed resolves should fail the run'
fi
[[ $(wc -l <"$METADATA_FAILURES_FILE.calls") == 3 ]] || fail 'resolve was attempted more than three times'
! has_call build || fail 'build ran after resolve gave up'
has_message 'could not resolve a full main revision' || fail 'give-up was not reported'
echo 0 >"$METADATA_FAILURES_FILE"
echo 'PASS: resolve gives up after three attempts without building'

reset_case
ACTIVE_SESSION=yes
agent_rebuild_run github:developing-today/code/main || fail 'active-session deferral should be successful'
[[ ${#CALLS[@]} == 0 ]] || fail 'active session reached build/switch commands'
has_message 'policy keep-active-session-guard' || fail 'active-session deferral did not name the selected policy'
echo 'PASS: active interactive session defers before build'

reset_case
ACTIVE_SESSION=remote
agent_rebuild_run github:developing-today/code/main || fail 'remote interactive-session deferral should be successful'
[[ ${#CALLS[@]} == 0 ]] || fail 'remote interactive session reached build/switch commands'
has_message 'active interactive session' || fail 'remote active-session deferral was not reported'
echo 'PASS: remote interactive session defers before build'

reset_case
agent_rebuild_run github:developing-today/code/main || fail 'healthy run should succeed'
has_call build && has_call dry-activate && has_call switch || fail 'healthy run skipped a pre-switch gate or activation'
[[ $CURRENT_SYSTEM == /nix/store/new-system ]] || fail 'healthy run did not activate the new generation'
[[ ${#FLAKE_REFS[@]} == 3 ]] || fail 'build, dry activation, and switch did not all receive one resolved ref'
for ref in "${FLAKE_REFS[@]}"; do [[ $ref == "github:developing-today/code/$LOCKED_REV#amd" ]] || fail 'the run changed flake revisions between gates'; done
has_call 'health:nix-daemon.service' && has_call 'health:dhcpcd.service' && has_call 'health:tailscaled.service' || fail 'healthy run skipped critical service probes'
echo 'PASS: healthy build/check/switch passes critical service probes'

reset_case
# Oracle: user@1000 is inactive by design when the user has neither an
# interactive session nor linger; this must not roll back an otherwise healthy
# system generation.
INACTIVE_HEALTH_UNIT=user@1000.service
agent_rebuild_run github:developing-today/code/main || fail 'an inactive non-lingering user manager should not fail system health'
[[ $CURRENT_SYSTEM == /nix/store/new-system ]] || fail 'an inactive user manager rolled back the healthy system generation'
! has_call 'health:user@1000.service' || fail 'the optional non-lingering user manager was probed as a required system service'
echo 'PASS: optional user manager inactivity does not roll back a healthy system'

reset_case
FAILED_HEALTH_UNIT=dhcpcd.service
if agent_rebuild_run github:developing-today/code/main; then
  fail 'failed post-switch health probe should fail the run'
fi
has_call rollback || fail 'post-switch health failure did not roll back'
[[ $CURRENT_SYSTEM == "$OLD_SYSTEM" ]] || fail 'post-switch health failure did not restore the prior generation'
has_message 'health probe failed: dhcpcd.service' || fail 'failed health probe was not reported'
echo 'PASS: failed post-switch health probe rolls back and reports the unit'

reset_case
DRY_STATUS=1
if agent_rebuild_run github:developing-today/code/main; then
  fail 'dry-activation failure should fail the run'
fi
[[ $CURRENT_SYSTEM == "$OLD_SYSTEM" ]] || fail 'dry-activation failure changed the generation'
! has_call switch || fail 'switch ran after dry-activation failure'
echo 'PASS: pre-switch dry-activation failure leaves the generation unchanged'

reset_case
SWITCH_STATUS=1
if agent_rebuild_run github:developing-today/code/main; then
  fail 'switch failure should fail the run'
fi
has_call rollback || fail 'partially applied switch failure did not roll back'
[[ $CURRENT_SYSTEM == "$OLD_SYSTEM" ]] || fail 'switch failure did not restore the prior generation'
echo 'PASS: partially applied switch failure rolls back'

reset_case
TEST_TIME=0300
agent_rebuild_run github:developing-today/code/main || fail 'outside-window deferral should be successful'
[[ ${#CALLS[@]} == 0 ]] || fail 'outside-window trigger reached build/switch commands'
has_message 'outside the 04:00' || fail 'outside-window deferral was not reported'
echo 'PASS: out-of-window manual trigger defers safely'
