#!/usr/bin/env bash
# test-fleet-binary-keeper.sh — behaviour tests for
# scripts/muse/fleet-binary-keeper.sh (#18344 slice (a)).
#
# Oracle: the keeper, driven by a stubbed `gh` (no network, no real
# releases), must satisfy the U5 convergence behaviours for the fleet
# binary:
#   up-to-date      installed sha == published sha -> exit 0, state match
#   behind          drift + verified download + healthy new binary
#                   -> exit 0, target swapped, prior retained at
#                      <target>.keeper-prev, state restored
#   bad checksum    published sha does not match the download
#                   -> exit 1, installed binary untouched, state error
#   failed health   new binary's --version fails after the swap
#                   -> exit 1, prior binary restored, state health-failed
#   check-only      drift with --check-only -> exit 3, target
#                   untouched, state drift with pending=<tag>
#
# Usage: scripts/muse/test-fleet-binary-keeper.sh [keeper-path]
# Exit 0 when every case passes, 1 otherwise.
set -uo pipefail

KEEPER="${1:-$(cd "$(dirname "$0")" && pwd)/fleet-binary-keeper.sh}"
[ -f "$KEEPER" ] || {
  echo "FAIL: keeper not found at $KEEPER"
  exit 1
}

WORK="$(mktemp -d "${TMPDIR:-/tmp}/keeper-test.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$WORK/stub" "$WORK/targets"

# --- fake binaries ---------------------------------------------------
make_bin() { # $1=path $2=version $3=health-exit
  cat >"$1" <<EOF
#!/bin/sh
if [ "\$1" = "--version" ]; then
  echo "fleet $2"
  exit $3
fi
echo "fake fleet $2"
exit 0
EOF
  chmod 755 "$1"
}
make_bin "$WORK/old-bin" 1.0.0 0
make_bin "$WORK/new-bin" 2.0.0 0
make_bin "$WORK/sick-bin" 2.0.0 1

NEW_SHA="$(sha256sum "$WORK/new-bin" | awk '{print $1}')"
SICK_SHA="$(sha256sum "$WORK/sick-bin" | awk '{print $1}')"

# --- stubbed gh ------------------------------------------------------
# Serves exactly the two keeper call shapes:
#   gh api repos/<r>/releases?per_page=100 --jq <expr>   -> the tag
#   gh release download <tag> -R <r> -p <pat> [-O <out>|--clobber -O <out>]
# FAKE_GH_SHA overrides the published .sha256 content; FAKE_GH_BIN is
# the file served as the release asset.
cat >"$WORK/stub/gh" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
if [ "${1:-}" = "api" ]; then
  echo "${FAKE_GH_TAG:-fleet-static-test}"
  exit 0
fi
if [ "${1:-}" = "release" ] && [ "${2:-}" = "download" ]; then
  shift 2
  pat="" out=""
  while [ $# -gt 0 ]; do
    case "$1" in
    -p) pat=$2; shift 2 ;;
    -O) out=$2; shift 2 ;;
    -R) shift 2 ;;
    --clobber) shift ;;
    *) shift ;;
    esac
  done
  case "$pat" in
  *.sha256)
    line="${FAKE_GH_SHA:?}  fleet-x86_64-linux-musl"
    if [ "$out" = "-" ] || [ -z "$out" ]; then printf '%s\n' "$line"; else printf '%s\n' "$line" >"$out"; fi
    ;;
  *)
    if [ "$out" = "-" ] || [ -z "$out" ]; then cat "${FAKE_GH_BIN:?}"; else cp "$FAKE_GH_BIN" "$out"; fi
    ;;
  esac
  exit 0
fi
echo "stub gh: unexpected call: $*" >&2
exit 1
EOF
chmod 755 "$WORK/stub/gh"
export PATH="$WORK/stub:$PATH"
export FAKE_GH_TAG="fleet-static-test"

fails=0
note() {
  echo "$1: $2"
  [ "$1" = "PASS" ] || fails=$((fails + 1))
}
sha_of() { sha256sum "$1" | awk '{print $1}'; }
state_status() { awk '{for (i = 1; i <= NF; i++) if ($i ~ /^status=/) {sub(/^status=/, "", $i); print $i}}' "$1" 2>/dev/null; }
state_pending() { awk '{for (i = 1; i <= NF; i++) if ($i ~ /^pending=/) {sub(/^pending=/, "", $i); print $i}}' "$1" 2>/dev/null; }

run_keeper() { # $1=target-name; extra args in ${@:2}; echoes rc
  local name=$1
  shift
  local health_args=()
  if [ -n "${KEEPER_HEALTH_COMMAND:-}" ]; then
    health_args=(--health-command "$KEEPER_HEALTH_COMMAND")
  fi
  # Success/drift fixtures supply both allow hooks; match and --check-only
  # never execute them, so passing them unconditionally is safe here.
  bash "$KEEPER" --target "$WORK/targets/$name" --repo fake/fake \
    --log-file "$WORK/$name.log" --state-file "$WORK/$name.state" \
    "${health_args[@]}" \
    --broker-health-command "printf '%s' '{\"refreshing\":false}'" \
    --safe-window-command "${KEEPER_SAFE_WINDOW_COMMAND:-true}" "$@" >/dev/null 2>&1
  echo $?
}
run_keeper_without_hooks() { # drift with no gate hooks: must fail closed
  local name=$1
  shift
  bash "$KEEPER" --target "$WORK/targets/$name" --repo fake/fake \
    --log-file "$WORK/$name.log" --state-file "$WORK/$name.state" "$@" >/dev/null 2>&1
  echo $?
}

# --- case 1: up-to-date ----------------------------------------------
cp "$WORK/new-bin" "$WORK/targets/c1"
export FAKE_GH_SHA="$NEW_SHA" FAKE_GH_BIN="$WORK/new-bin"
rc=$(run_keeper c1)
if [ "$rc" -eq 0 ] && [ "$(state_status "$WORK/c1.state")" = "match" ]; then
  note PASS "up-to-date: exit 0, state status=match"
else
  note FAIL "up-to-date: rc=$rc status=$(state_status "$WORK/c1.state")"
fi

# --- case 2: behind, healthy new binary -------------------------------
cp "$WORK/old-bin" "$WORK/targets/c2"
rc=$(run_keeper c2)
if [ "$rc" -eq 0 ] && [ "$(sha_of "$WORK/targets/c2")" = "$NEW_SHA" ] &&
  [ -f "$WORK/targets/c2.keeper-prev" ] && [ "$(sha_of "$WORK/targets/c2.keeper-prev")" != "$NEW_SHA" ] &&
  [ "$(state_status "$WORK/c2.state")" = "restored" ]; then
  note PASS "behind: swapped, prior retained, state status=restored"
else
  note FAIL "behind: rc=$rc sha=$(sha_of "$WORK/targets/c2") status=$(state_status "$WORK/c2.state")"
fi

# --- case 3: bad checksum ----------------------------------------------
cp "$WORK/old-bin" "$WORK/targets/c3"
old_sha=$(sha_of "$WORK/targets/c3")
export FAKE_GH_SHA="0000000000000000000000000000000000000000000000000000000000000000"
rc=$(run_keeper c3)
export FAKE_GH_SHA="$NEW_SHA"
if [ "$rc" -eq 1 ] && [ "$(sha_of "$WORK/targets/c3")" = "$old_sha" ] &&
  [ "$(state_status "$WORK/c3.state")" = "error" ]; then
  note PASS "bad checksum: exit 1, installed untouched, state status=error"
else
  note FAIL "bad checksum: rc=$rc sha=$(sha_of "$WORK/targets/c3") status=$(state_status "$WORK/c3.state")"
fi

# --- case 4: failed health ---------------------------------------------
cp "$WORK/old-bin" "$WORK/targets/c4"
old_sha=$(sha_of "$WORK/targets/c4")
export FAKE_GH_SHA="$SICK_SHA" FAKE_GH_BIN="$WORK/sick-bin"
rc=$(run_keeper c4)
export FAKE_GH_SHA="$NEW_SHA" FAKE_GH_BIN="$WORK/new-bin"
if [ "$rc" -eq 1 ] && [ "$(sha_of "$WORK/targets/c4")" = "$old_sha" ] &&
  [ "$(state_status "$WORK/c4.state")" = "health-failed" ]; then
  note PASS "failed health: exit 1, prior restored, state status=health-failed"
else
  note FAIL "failed health: rc=$rc sha=$(sha_of "$WORK/targets/c4") status=$(state_status "$WORK/c4.state")"
fi

# --- case 5: check-only drift ------------------------------------------
cp "$WORK/old-bin" "$WORK/targets/c5"
old_sha=$(sha_of "$WORK/targets/c5")
rc=$(run_keeper c5 --check-only)
if [ "$rc" -eq 3 ] && [ "$(sha_of "$WORK/targets/c5")" = "$old_sha" ] &&
  [ "$(state_status "$WORK/c5.state")" = "drift" ] &&
  [ "$(state_pending "$WORK/c5.state")" = "fleet-static-test" ]; then
  note PASS "check-only: exit 3, target untouched, state status=drift pending=fleet-static-test"
else
  note FAIL "check-only: rc=$rc status=$(state_status "$WORK/c5.state") pending=$(state_pending "$WORK/c5.state")"
fi

# --- case 6: drift without gate hooks fails closed ---------------------
cp "$WORK/old-bin" "$WORK/targets/c6"
old_sha=$(sha_of "$WORK/targets/c6")
printf 'prior backup\n' >"$WORK/targets/c6.keeper-prev"
prev_before="$(sha_of "$WORK/targets/c6.keeper-prev")"
rc=$(run_keeper_without_hooks c6)
if [ "$rc" -eq 4 ] && [ "$(sha_of "$WORK/targets/c6")" = "$old_sha" ] &&
  [ "$(sha_of "$WORK/targets/c6.keeper-prev")" = "$prev_before" ] &&
  [ "$(state_status "$WORK/c6.state")" = "deferred-health" ] &&
  [ "$(state_pending "$WORK/c6.state")" = "fleet-static-test" ]; then
  note PASS "missing hooks: exit 4, target and prior preserved, state deferred-health"
else
  note FAIL "missing hooks: rc=$rc status=$(state_status "$WORK/c6.state") pending=$(state_pending "$WORK/c6.state")"
fi

# --- case 7: keeper holds the shared transition lock through the gates --
# The safe-window hook must be unable to acquire the same lock after the
# broker gate and before the binary swap. This proves exclusion over the
# gate-to-swap interval rather than relying on a point-in-time health read.
lock_file="$WORK/keeper-transition.lock"
lock_observed="$WORK/keeper-lock-observed"
health_lock_observed="$WORK/keeper-health-lock-observed"
rm -f "$lock_file" "$lock_observed" "$health_lock_observed"
safe_window="if flock -n '$lock_file' -c true; then printf free > '$lock_observed'; exit 1; else printf busy > '$lock_observed'; fi"
health_command="if flock -n '$lock_file' -c true; then printf free > '$health_lock_observed'; exit 1; else printf busy > '$health_lock_observed'; fi"
cp "$WORK/old-bin" "$WORK/targets/c7"
export FLEET_BINARY_TRANSITION_LOCK_FILE="$lock_file"
export KEEPER_SAFE_WINDOW_COMMAND="$safe_window"
export KEEPER_HEALTH_COMMAND="$health_command"
rc=$(run_keeper c7)
unset FLEET_BINARY_TRANSITION_LOCK_FILE KEEPER_SAFE_WINDOW_COMMAND KEEPER_HEALTH_COMMAND
if [ "$rc" -eq 0 ] && [ "$(sha_of "$WORK/targets/c7")" = "$NEW_SHA" ] &&
  [ "$(state_status "$WORK/c7.state")" = "restored" ] &&
  [ "$(cat "$lock_observed" 2>/dev/null)" = "busy" ] &&
  [ "$(cat "$health_lock_observed" 2>/dev/null)" = "busy" ]; then
  note PASS "shared transition lock: gates and post-swap health exclude refresh admission"
else
  note FAIL "shared transition lock: rc=$rc status=$(state_status "$WORK/c7.state") gate=$(cat "$lock_observed" 2>/dev/null) health=$(cat "$health_lock_observed" 2>/dev/null)"
fi

# --- case 8: an admitted refresh blocks the keeper swap -----------------
refresh_lock="$WORK/refresh-transition.lock"
rm -f "$refresh_lock"
exec 8>>"$refresh_lock"
flock -n 8
cp "$WORK/old-bin" "$WORK/targets/c8"
old_sha=$(sha_of "$WORK/targets/c8")
export FLEET_BINARY_TRANSITION_LOCK_FILE="$refresh_lock"
rc=$(run_keeper c8)
unset FLEET_BINARY_TRANSITION_LOCK_FILE
flock -u 8
exec 8>&-
if [ "$rc" -eq 4 ] && [ "$(sha_of "$WORK/targets/c8")" = "$old_sha" ] &&
  [ "$(state_status "$WORK/c8.state")" = "deferred-refresh" ] &&
  [ "$(state_pending "$WORK/c8.state")" = "fleet-static-test" ]; then
  note PASS "refresh holds shared lock: keeper defers without changing target"
else
  note FAIL "refresh holds shared lock: rc=$rc status=$(state_status "$WORK/c8.state") sha=$(sha_of "$WORK/targets/c8")"
fi

if [ "$fails" -eq 0 ]; then
  echo "test-fleet-binary-keeper: all 8 cases passed"
  exit 0
fi
echo "test-fleet-binary-keeper: $fails case(s) failed"
exit 1
