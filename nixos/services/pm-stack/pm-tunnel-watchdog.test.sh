#!/usr/bin/env bash
# Test for nixos/services/pm-stack/pm-tunnel-watchdog.sh (#6992, #18494).
# Contract: run with no arguments as
# `bash nixos/services/pm-stack/pm-tunnel-watchdog.test.sh`.
#
# Oracle (the issue's acceptance criteria):
#   - A failed end-to-end check counts a failure even while /ready
#     returns 200 (#18494).
#   - Three consecutive failures of either check restart pm-tunnel
#     exactly once; any full success resets the counter.
#   - An Access login redirect (3xx) or an edge error (5xx) through the
#     public hostname is a failure; only a 2xx passes.
#   - With no curl config file the end-to-end check is skipped and the
#     watchdog keeps the #6992 /ready-only behaviour.
#
# curl and systemctl are stubs; the watchdog under test is this repo's
# script with its placeholders substituted by the stubs, exactly as the
# NixOS module substitutes the real paths. No network, no systemd and
# no credential is touched (the curl config is an empty fixture).
set -uo pipefail

if [[ $# -ne 0 ]]; then
  echo "usage: bash nixos/services/pm-stack/pm-tunnel-watchdog.test.sh" >&2
  exit 2
fi

here="$(dirname -- "$(realpath -- "$0")")"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/stubbin" "$work/home"

# The stub answers by URL: the loopback /ready probe reads
# $READY_MODE_FILE (ok | httpfail | connerr); the public probe reads
# $EDGE_MODE_FILE (an HTTP status such as 200, 302 or 502, or
# timeout). It also records whether the public probe was sent with -K.
cat >"$work/stubbin/curl" <<'STUB'
#!/usr/bin/env bash
url="${*: -1}"
case "$url" in
http://127.0.0.1:*/ready)
  case "$(cat "$READY_MODE_FILE")" in
  ok) exit 0 ;;
  httpfail) exit 22 ;;
  connerr) exit 7 ;;
  *) exit 99 ;;
  esac
  ;;
https://*)
  for a in "$@"; do
    if [[ $a == -K ]]; then echo K >>"$EDGE_LOG"; fi
  done
  echo edge >>"$EDGE_LOG"
  mode="$(cat "$EDGE_MODE_FILE")"
  if [[ $mode == timeout ]]; then
    printf '000'
    exit 28
  fi
  printf '%s' "$mode"
  exit 0
  ;;
esac
exit 99
STUB

cat >"$work/stubbin/systemctl" <<'STUB'
#!/usr/bin/env bash
echo "$@" >>"$RESTART_LOG"
exit 0
STUB
chmod +x "$work/stubbin/curl" "$work/stubbin/systemctl"

export READY_MODE_FILE="$work/ready-mode"
export EDGE_MODE_FILE="$work/edge-mode"
export EDGE_LOG="$work/edge.log"
export RESTART_LOG="$work/restarts.log"
export HOME="$work/home"
curlrc="$work/edge.curlrc"

render() { # render <edgeUrl> -> watchdog.sh
  sed -e "s|@curl@|$work/stubbin/curl|g" \
    -e "s|@systemctl@|$work/stubbin/systemctl|g" \
    -e "s|@readyUrl@|http://127.0.0.1:9/ready|g" \
    -e "s|@edgeUrl@|$1|g" \
    -e "s|@edgeCurlConfig@|$curlrc|g" \
    "$here/pm-tunnel-watchdog.sh" >"$work/watchdog.sh"
}

countFile="$HOME/.local/state/pm-tunnel-watchdog/consecutive-failures"
failures=0

check() { # check <description> <expected> <actual>
  if [[ $2 == "$3" ]]; then
    echo "PASS: $1"
  else
    echo "FAIL: $1 (expected [$2], got [$3])"
    failures=$((failures + 1))
  fi
}

counter() { cat "$countFile" 2>/dev/null || echo "missing"; }
restarts() { grep -c '' "$RESTART_LOG" 2>/dev/null || echo 0; }
edge_calls() { grep -c '^edge$' "$EDGE_LOG" 2>/dev/null || echo 0; }
run_watchdog() { bash "$work/watchdog.sh" >/dev/null 2>"$work/stderr"; }
reset_state() { rm -f "$countFile" "$RESTART_LOG" "$EDGE_LOG"; }

render "https://queue-broker.example.test/healthz"
: >"$curlrc"

# 1. Healthy: both checks pass — counter 0, no restart.
echo ok >"$READY_MODE_FILE"
echo 200 >"$EDGE_MODE_FILE"
run_watchdog
check "healthy run leaves counter at 0" "0" "$(counter)"
check "healthy run never restarts" "0" "$(restarts)"
check "healthy run sends the end-to-end probe once" "1" "$(edge_calls)"
check "end-to-end probe reads the curl config (-K)" "1" \
  "$(grep -c '^K$' "$EDGE_LOG")"

# 2. The #18484 shape: /ready 200, public route times out. Each run
#    counts a failure; the third restarts pm-tunnel exactly once.
echo timeout >"$EDGE_MODE_FILE"
run_watchdog
check "end-to-end timeout counts 1 while /ready is 200" "1" "$(counter)"
check "first failure does not restart" "0" "$(restarts)"
grep -q "end-to-end" "$work/stderr"
check "failure log names the end-to-end check" "0" "$?"
run_watchdog
check "second failure counts 2" "2" "$(counter)"
run_watchdog
check "third failure resets counter" "0" "$(counter)"
check "third failure restarts exactly once" "1" "$(restarts)"
check "restart targets pm-tunnel.service" \
  "--user restart pm-tunnel.service" "$(cat "$RESTART_LOG")"

# 3. An edge 502 and an Access login redirect are failures too.
reset_state
echo 502 >"$EDGE_MODE_FILE"
run_watchdog
check "edge 502 counts as a failure" "1" "$(counter)"
echo 302 >"$EDGE_MODE_FILE"
run_watchdog
check "Access redirect (302) counts as a failure" "2" "$(counter)"

# 4. A full success after failures resets the counter, no restart.
echo 200 >"$EDGE_MODE_FILE"
run_watchdog
check "full success resets the counter" "0" "$(counter)"
check "full success does not restart" "0" "$(restarts)"

# 5. Mixed failures share one counter: /ready down, then edge down,
#    then /ready down again restarts.
reset_state
echo httpfail >"$READY_MODE_FILE"
echo 200 >"$EDGE_MODE_FILE"
run_watchdog
check "/ready failure with edge 200 counts 1" "1" "$(counter)"
echo ok >"$READY_MODE_FILE"
echo 502 >"$EDGE_MODE_FILE"
run_watchdog
check "edge failure continues the same counter" "2" "$(counter)"
echo connerr >"$READY_MODE_FILE"
echo 200 >"$EDGE_MODE_FILE"
run_watchdog
check "third mixed failure restarts once" "1" "$(restarts)"
check "third mixed failure resets counter" "0" "$(counter)"

# 6. No curl config: end-to-end check skipped, /ready-only behaviour.
reset_state
rm -f "$curlrc"
echo ok >"$READY_MODE_FILE"
echo 502 >"$EDGE_MODE_FILE"
run_watchdog
check "missing curl config skips the end-to-end probe" "0" "$(edge_calls)"
check "missing curl config with /ready 200 passes" "0" "$(counter)"
grep -q "end-to-end check skipped" "$work/stderr"
check "skip is logged" "0" "$?"
echo httpfail >"$READY_MODE_FILE"
run_watchdog
check "missing curl config still counts /ready failures" "1" "$(counter)"

# 7. Empty edge URL disables the end-to-end check entirely.
reset_state
: >"$curlrc"
render ""
echo ok >"$READY_MODE_FILE"
echo 502 >"$EDGE_MODE_FILE"
run_watchdog
check "empty edge URL sends no end-to-end probe" "0" "$(edge_calls)"
check "empty edge URL with /ready 200 passes" "0" "$(counter)"

if [[ $failures -gt 0 ]]; then
  echo "pm-tunnel-watchdog.test.sh: $failures check(s) failed" >&2
  exit 1
fi
echo "pm-tunnel-watchdog.test.sh: all checks passed"
