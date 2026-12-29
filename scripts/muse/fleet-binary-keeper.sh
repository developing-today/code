#!/usr/bin/env bash
# fleet-binary-keeper.sh — keep a seat's installed fleet binary current
# with the newest fleet-static-* release on developing-today/code.
#
#   scripts/muse/fleet-binary-keeper.sh [--target <path>]
#                                        [--repo <owner/name>]
#                                        [--log-file <path>]
#                                        [--state-file <path>]
#                                        [--health-command <cmd>]
#                                        [--broker-health-command <cmd>]
#                                        [--safe-window-command <cmd>]
#                                        [--check-only]
#
# Compares the sha256 of the installed binary against the .sha256
# asset published with the newest fleet-static-* release (the oracle:
# the published sum is what the installed binary must hash to). On a
# match it logs and exits 0. On drift it downloads the release asset,
# verifies its sha256 against the published sum, and only then swaps
# the target — a corrupt or partial download never touches the
# installed binary. Before a swap the installed binary is retained at
# <target>.keeper-prev; after the swap a health check runs (default:
# "<target> --version"; override with --health-command, which runs
# under bash -c with KEEPER_TARGET set). A failed health check
# restores the retained prior binary and exits 1, so the running
# binary is left in place. --check-only reports drift (exit 3)
# without restoring. Every run appends one timestamped line to the log
# file, including no-op matches, so a silent keeper is detectable,
# and writes one census-readable state line to the state file:
#   ts=<iso> binary=fleet target=<path> pin=<sha|unknown>
#   running=<sha|none> pending=<tag|none> status=<status>
# with status one of match | drift | swapping | restored | health-failed |
# error | deferred-health | deferred-refresh | deferred-window.
# On drift both gate hooks are required: broker stdout must be JSON with
# boolean refreshing:false and the safe-window hook must exit 0. Both run
# read-only under bash -c with KEEPER_TARGET, timeout 10s + 2s kill grace.
# Denial/unknown exits 4 with pending tag, preserving target and prior.
# Before the hooks, the keeper takes a nonblocking shared transition lock
# (FLEET_BINARY_TRANSITION_LOCK_FILE, default $HOME/tools/.muse-binary-transition.lock)
# and holds it through post-swap health. Refresh admission honors this same
# lock. Match/check-only skip hooks and the lock.
# The drift census (#14134 / #18344) reads pin vs running vs
# pending from that line. Run it on the alignment cadence (every 15
# minutes) from cron or a systemd timer; see scripts/muse/README.md.
#
# Command line: the options above, each at most once, in either
# --opt value or --opt=value form; no positionals. Checked before any
# subprocess (doc/agents/operator-script-argument-contract.md, #3352).
set -euo pipefail

usage() {
  printf '%s\n' 'Usage: fleet-binary-keeper.sh [--target <path>] [--repo <owner/name>]' \
    '  [--log-file <path>] [--state-file <path>] [--health-command <cmd>]' \
    '  [--broker-health-command <cmd>] [--safe-window-command <cmd>] [--check-only]'
}
die_usage() {
  echo "fleet-binary-keeper: $1" >&2
  exit 2
}

TARGET=""
REPO=""
LOG_FILE=""
STATE_FILE=""
HEALTH_COMMAND=""
BROKER_HEALTH_COMMAND=""
SAFE_WINDOW_COMMAND=""
CHECK_ONLY=0
while [ $# -gt 0 ]; do
  arg=$1
  shift
  case "$arg" in
  -h | --help)
    [ $# -eq 0 ] || die_usage "--help takes no further arguments"
    usage
    exit 0
    ;;
  --target | --repo | --log-file | --state-file | --health-command | --broker-health-command | --safe-window-command)
    [ $# -ge 1 ] || die_usage "$arg requires a non-empty value"
    val=$1
    shift
    [ -n "$val" ] || die_usage "$arg requires a non-empty value"
    case "$val" in
    -*) die_usage "$arg requires a value, not another option ($val)" ;;
    esac
    case "$arg" in
    --target)
      [ -z "$TARGET" ] || die_usage "duplicate --target"
      TARGET="$val"
      ;;
    --repo)
      [ -z "$REPO" ] || die_usage "duplicate --repo"
      REPO="$val"
      ;;
    --log-file)
      [ -z "$LOG_FILE" ] || die_usage "duplicate --log-file"
      LOG_FILE="$val"
      ;;
    --state-file)
      [ -z "$STATE_FILE" ] || die_usage "duplicate --state-file"
      STATE_FILE="$val"
      ;;
    --health-command)
      [ -z "$HEALTH_COMMAND" ] || die_usage "duplicate --health-command"
      HEALTH_COMMAND="$val"
      ;;
    --broker-health-command)
      [ -z "$BROKER_HEALTH_COMMAND" ] || die_usage "duplicate --broker-health-command"
      BROKER_HEALTH_COMMAND="$val"
      ;;
    --safe-window-command)
      [ -z "$SAFE_WINDOW_COMMAND" ] || die_usage "duplicate --safe-window-command"
      SAFE_WINDOW_COMMAND="$val"
      ;;
    esac
    ;;
  --target=* | --repo=* | --log-file=* | --state-file=* | --health-command=* | --broker-health-command=* | --safe-window-command=*)
    opt="${arg%%=*}"
    val="${arg#*=}"
    [ -n "$val" ] || die_usage "$opt requires a non-empty value"
    case "$opt" in
    --target)
      [ -z "$TARGET" ] || die_usage "duplicate --target"
      TARGET="$val"
      ;;
    --repo)
      [ -z "$REPO" ] || die_usage "duplicate --repo"
      REPO="$val"
      ;;
    --log-file)
      [ -z "$LOG_FILE" ] || die_usage "duplicate --log-file"
      LOG_FILE="$val"
      ;;
    --state-file)
      [ -z "$STATE_FILE" ] || die_usage "duplicate --state-file"
      STATE_FILE="$val"
      ;;
    --health-command)
      [ -z "$HEALTH_COMMAND" ] || die_usage "duplicate --health-command"
      HEALTH_COMMAND="$val"
      ;;
    --broker-health-command)
      [ -z "$BROKER_HEALTH_COMMAND" ] || die_usage "duplicate --broker-health-command"
      BROKER_HEALTH_COMMAND="$val"
      ;;
    --safe-window-command)
      [ -z "$SAFE_WINDOW_COMMAND" ] || die_usage "duplicate --safe-window-command"
      SAFE_WINDOW_COMMAND="$val"
      ;;
    esac
    ;;
  --check-only)
    [ "$CHECK_ONLY" -eq 0 ] || die_usage "duplicate --check-only"
    CHECK_ONLY=1
    ;;
  -*)
    die_usage "unknown flag $arg"
    ;;
  *)
    die_usage "unexpected positional argument: $arg"
    ;;
  esac
done

TARGET="${TARGET:-$HOME/tools/fleet}"
REPO="${REPO:-developing-today/code}"
LOG_FILE="${LOG_FILE:-$HOME/.local/state/fleet/fleet-binary-keeper.log}"
STATE_FILE="${STATE_FILE:-$(dirname "$LOG_FILE")/fleet-binary-keeper.state}"
ASSET="fleet-x86_64-linux-musl"
PREV="$TARGET.keeper-prev"

tag=""
expected=""
installed="none"

mkdir -p "$(dirname "$LOG_FILE")" "$(dirname "$STATE_FILE")"
log() {
  local line
  line="$(date -u +%Y-%m-%dT%H:%M:%SZ) $1"
  echo "$line"
  echo "$line" >>"$LOG_FILE"
}

# One census-readable line, rewritten atomically on every exit path:
# pin/running/pending + the run's terminal status (#18344 criterion:
# the pin/running/pending state is visible to the drift census).
write_state() {
  local status=$1 pending=$2 tmp_state
  # || tmp_state="" keeps the guard reachable under set -e. An empty
  # result must fail by name (#24181): continuing would report a status
  # the drift census cannot see, via an unnamed redirect error.
  tmp_state="$(mktemp "$(dirname "$STATE_FILE")/.fleet-binary-keeper-state.XXXXXX")" || tmp_state=""
  if [ -z "$tmp_state" ] || [ ! -f "$tmp_state" ]; then
    echo "fleet-binary-keeper: mktemp failed creating the state temp file in $(dirname "$STATE_FILE"); refusing to report a status the census cannot see" >&2
    exit 1
  fi
  printf 'ts=%s binary=fleet target=%s pin=%s running=%s pending=%s status=%s\n' \
    "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$TARGET" "${expected:-unknown}" \
    "$installed" "$pending" "$status" >"$tmp_state"
  mv "$tmp_state" "$STATE_FILE"
}

run_health() {
  # $1 = binary to probe. A custom --health-command runs under bash -c
  # with KEEPER_TARGET pointing at the swapped-in binary.
  if [ -n "$HEALTH_COMMAND" ]; then
    KEEPER_TARGET="$1" bash -c "$HEALTH_COMMAND" >/dev/null 2>&1
  elif command -v timeout >/dev/null 2>&1; then
    timeout 30 "$1" --version >/dev/null 2>&1
  else
    "$1" --version >/dev/null 2>&1
  fi
}

# The newest fleet-static-* release is the reference build of current
# main: the fleet-static-release workflow publishes one from main on a
# daily cadence (#14999), and publish-fleet.sh remains the manual path.
tag="$(gh api "repos/$REPO/releases?per_page=100" --jq \
  '[.[] | select(.tag_name | startswith("fleet-static-"))] | sort_by(.published_at) | last | .tag_name // empty')"
if [ -z "$tag" ]; then
  write_state error none
  log "error: no fleet-static-* release found on $REPO; installed binary left untouched"
  exit 1
fi

expected="$(gh release download "$tag" -R "$REPO" -p "$ASSET.sha256" -O - | awk 'NR == 1 {print $1}')"
if ! printf '%s' "$expected" | grep -qE '^[0-9a-f]{64}$'; then
  write_state error none
  log "error: $tag published a malformed sha256 ($expected); installed binary left untouched"
  exit 1
fi

if [ -f "$TARGET" ]; then
  installed="$(sha256sum "$TARGET" | awk '{print $1}')"
fi

if [ "$installed" = "$expected" ]; then
  write_state match none
  log "match tag=$tag sha256=${expected:0:12} target=$TARGET"
  exit 0
fi

if [ "$CHECK_ONLY" -eq 1 ]; then
  write_state drift "$tag"
  log "drift tag=$tag installed=${installed:0:12} expected=${expected:0:12} target=$TARGET (check-only; not restored)"
  exit 3
fi

target_dir="$(dirname "$TARGET")"
mkdir -p "$target_dir"
tmp="$(mktemp "$target_dir/.fleet-binary-keeper.XXXXXX")" || tmp=""
if [ -z "$tmp" ] || [ ! -f "$tmp" ]; then
  write_state error none
  log "error: mktemp failed creating the download temp file in $target_dir; installed binary left untouched"
  exit 1
fi
trap 'rm -f "$tmp"' EXIT
gh release download "$tag" -R "$REPO" -p "$ASSET" --clobber -O "$tmp"
actual="$(sha256sum "$tmp" | awk '{print $1}')"
if [ "$actual" != "$expected" ]; then
  write_state error none
  log "error: downloaded $tag asset failed sha256 verification (got ${actual:0:12}, expected ${expected:0:12}); installed binary left untouched"
  exit 1
fi
chmod 755 "$tmp"

# Point-in-time checks only: callers must synchronize refresh/admission and
# concurrent keepers externally for the entire check/swap/health interval.
# Nothing above this gate modifies TARGET or PREV, including on deferral.
defer() {
  write_state "$1" "$tag"
  log "$1 tag=$tag target=$TARGET ($2; installed binary and prior left untouched)"
  exit 4
}
[ -n "$BROKER_HEALTH_COMMAND" ] || defer deferred-health "broker health hook missing"
[ -n "$SAFE_WINDOW_COMMAND" ] || defer deferred-window "safe-window hook missing"
command -v timeout >/dev/null 2>&1 || defer deferred-health "timeout unavailable"
command -v python3 >/dev/null 2>&1 || defer deferred-health "JSON parser unavailable"
command -v flock >/dev/null 2>&1 || defer deferred-refresh "flock unavailable"
TRANSITION_LOCK_FILE="${FLEET_BINARY_TRANSITION_LOCK_FILE:-$HOME/tools/.muse-binary-transition.lock}"
if ! mkdir -p "$(dirname "$TRANSITION_LOCK_FILE")" ||
  ! (umask 077 && : >>"$TRANSITION_LOCK_FILE"); then
  defer deferred-refresh "shared transition lock file unavailable"
fi
if ! { exec 9>>"$TRANSITION_LOCK_FILE" && flock -n 9; } 2>/dev/null; then
  defer deferred-refresh "shared transition lock busy or unavailable"
fi
# The descriptor remains open through post-swap health, and child hooks
# inherit it. Refresh admission uses the same lock, closing the race between
# the point-in-time health answer and the actual swap.
# Hooks must be read-only, not start a refresh or request credentials. Never
# interpret a failed/timeout probe's partial output as an idle broker.
if ! broker_json="$(KEEPER_TARGET="$TARGET" timeout --kill-after=2 10 \
  bash -c "$BROKER_HEALTH_COMMAND" 2>/dev/null)"; then
  defer deferred-health "broker health probe failed or timed out"
fi
broker_status=0
python3 -I -c '
import json, sys
try:
    value = json.load(sys.stdin)
    if not isinstance(value, dict) or type(value.get("refreshing")) is not bool:
        sys.exit(1)
    sys.exit(10 if value["refreshing"] else 0)
except (ValueError, TypeError):
    sys.exit(1)
' <<<"$broker_json" 2>/dev/null || broker_status=$?
case "$broker_status" in
0) ;;
10) defer deferred-refresh "broker refreshing" ;;
*) defer deferred-health "broker health unknown or malformed" ;;
esac
if ! KEEPER_TARGET="$TARGET" timeout --kill-after=2 10 \
  bash -c "$SAFE_WINDOW_COMMAND" >/dev/null 2>&1; then
  defer deferred-window "safe window denied, failed or timed out"
fi

# Retain the prior binary until the post-swap health check passes:
# it is the rollback if the new build cannot run (#18344 criteria —
# a health failure leaves the running binary in place).
retained=0
old_installed="$installed"
if [ -f "$TARGET" ]; then
  cp -p "$TARGET" "$PREV"
  retained=1
fi
write_state swapping "$tag"
mv "$tmp" "$TARGET"
trap - EXIT

if run_health "$TARGET"; then
  installed="$expected"
  write_state restored none
  if [ "$retained" -eq 1 ]; then
    log "restored tag=$tag from=${old_installed:0:12} to=${expected:0:12} target=$TARGET health=ok prior_retained=$PREV"
  else
    log "restored tag=$tag from=none to=${expected:0:12} target=$TARGET health=ok prior_retained=none"
  fi
  exit 0
fi

# Health failed: put the retained prior back (or remove the new
# binary when there was no prior) and report the failure.
if [ "$retained" -eq 1 ]; then
  mv "$PREV" "$TARGET"
  installed="$(sha256sum "$TARGET" | awk '{print $1}')"
else
  rm -f "$TARGET"
  installed="none"
fi
write_state health-failed none
log "error: $tag binary failed its post-swap health check; prior binary restored target=$TARGET"
exit 1
