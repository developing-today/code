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
#   - A configured end-to-end check with no curl config fails closed;
#     three consecutive failures restart pm-tunnel with the edge-config
#     failure named, even while /ready returns 200.
#   - An empty edge URL is the only way to intentionally disable the
#     end-to-end check.
#
#   - Dispatch HTTP 530 / Cloudflare 1033 counts even with a healthy
#     broker. Other statuses and unrelated 530s cannot trigger restarts.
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
https://dispatch.security.cab/health)
  echo dispatch >>"$EDGE_LOG"
  if [[ $1 != -q || " $* " == *" -K "* || " $* " == *" -L "* ]]; then
    echo unsafe >>"$EDGE_LOG"
    exit 99
  fi
  if [[ " $* " != *" -w :%{http_code} "* ]]; then exit 99; fi
  cat "$DISPATCH_MODE_FILE"
  exit 0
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

# The systemctl stub answers `is-failed` from $FAILED_UNITS_FILE (one
# unit per line) and logs it to $ISFAILED_LOG; every other call
# (restart, reset-failed) goes to $RESTART_LOG. A restart of a socket
# also clears it from the failed list, like systemd would.
cat >"$work/stubbin/systemctl" <<'STUB'
#!/usr/bin/env bash
if [[ $2 == is-failed ]]; then
  unit="${*: -1}"
  echo "$unit" >>"$ISFAILED_LOG"
  grep -qxF "$unit" "$FAILED_UNITS_FILE" 2>/dev/null
  exit $?
fi
echo "$@" >>"$RESTART_LOG"
if [[ $2 == restart && -f $FAILED_UNITS_FILE ]]; then
  grep -vxF "$3" "$FAILED_UNITS_FILE" >"$FAILED_UNITS_FILE.new" || true
  mv "$FAILED_UNITS_FILE.new" "$FAILED_UNITS_FILE"
fi
exit 0
STUB
chmod +x "$work/stubbin/curl" "$work/stubbin/systemctl"

export READY_MODE_FILE="$work/ready-mode"
export EDGE_MODE_FILE="$work/edge-mode"
export DISPATCH_MODE_FILE="$work/dispatch-mode"
export EDGE_LOG="$work/edge.log"
export RESTART_LOG="$work/restarts.log"
export FAILED_UNITS_FILE="$work/failed-units"
export ISFAILED_LOG="$work/is-failed.log"
export HOME="$work/home"
curlrc="$work/edge.curlrc"

render() { # render <edgeUrl> [originSockets] -> watchdog.sh
  sed -e "s|@curl@|$work/stubbin/curl|g" \
    -e "s|@originSockets@|${2:-}|g" \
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

# 6. Configured edge probe with a missing curl config is an edge-check
#    failure, not a healthy /ready-only run. After three 2-minute runs it
#    restarts the tunnel and names the unavailable probe configuration.
reset_state
rm -f "$curlrc"
render "https://queue-broker.security.cab/healthz"
echo ok >"$READY_MODE_FILE"
echo 200 >"$EDGE_MODE_FILE"
run_watchdog
check "missing edge curl config counts as a failure" "1" "$(counter)"
check "first missing-config failure does not restart" "0" "$(restarts)"
grep -q "end-to-end.*configuration.*unavailable" "$work/stderr"
check "missing edge configuration is named" "0" "$?"
run_watchdog
check "second missing-config failure increments count" "2" "$(counter)"
run_watchdog
check "third missing-config failure resets count" "0" "$(counter)"
check "third missing-config failure restarts tunnel once" "1" "$(restarts)"
check "restart still targets pm-tunnel.service" \
  "--user restart pm-tunnel.service" "$(cat "$RESTART_LOG")"

# 7. Empty edge URL disables the end-to-end check entirely.
reset_state
: >"$curlrc"
render ""
echo ok >"$READY_MODE_FILE"
echo 502 >"$EDGE_MODE_FILE"
run_watchdog
check "empty edge URL sends no end-to-end probe" "0" "$(edge_calls)"
check "empty edge URL with /ready 200 passes" "0" "$(counter)"

# 8. Origin sockets (#17145): a failed socket is reset and restarted
#    on the first run, even while the tunnel is healthy; healthy
#    sockets are only inspected; the tunnel counter is untouched.
reset_state
rm -f "$ISFAILED_LOG"
render "" "pm-dispatch.socket pm-aggregator.socket"
echo ok >"$READY_MODE_FILE"
printf 'pm-dispatch.socket\n' >"$FAILED_UNITS_FILE"
run_watchdog
check "both origin sockets are inspected" "2" "$(grep -c '' "$ISFAILED_LOG")"
check "failed origin socket is reset then restarted" \
  "--user reset-failed pm-dispatch.socket|--user restart pm-dispatch.socket" \
  "$(paste -sd'|' "$RESTART_LOG")"
grep -q "origin socket pm-dispatch.socket is failed" "$work/stderr"
check "the repair is logged" "0" "$?"
check "origin repair leaves the tunnel counter at 0" "0" "$(counter)"
rm -f "$RESTART_LOG"
run_watchdog
check "a repaired socket is not restarted again" "0" "$(restarts)"

# 9. A failed socket is repaired even when the tunnel check fails too,
#    and the tunnel failure still counts.
reset_state
printf 'pm-aggregator.socket\n' >"$FAILED_UNITS_FILE"
echo httpfail >"$READY_MODE_FILE"
run_watchdog
check "socket repaired during a tunnel failure" "1" \
  "$(grep -c 'restart pm-aggregator.socket' "$RESTART_LOG")"
check "tunnel failure still counts alongside the repair" "1" "$(counter)"

# 10. No origin sockets configured: systemctl is never asked.
reset_state
rm -f "$ISFAILED_LOG"
render ""
printf 'pm-dispatch.socket\n' >"$FAILED_UNITS_FILE"
echo ok >"$READY_MODE_FILE"
run_watchdog
check "empty socket list inspects nothing" "0" "$(grep -c '' "$ISFAILED_LOG" 2>/dev/null || echo 0)"
check "empty socket list restarts nothing" "0" "$(restarts)"

# 11. A registered connector and healthy queue broker can hide a
#     dispatch-specific 1033. After three observations, restart once.
reset_state
: >"$FAILED_UNITS_FILE"
render "https://queue-broker.example.test/healthz" "pm-aggregator.socket pm-dispatch.socket"
echo 200 >"$EDGE_MODE_FILE"
echo "error code: 1033:530" >"$DISPATCH_MODE_FILE"
run_watchdog
check "dispatch 1033 counts despite healthy broker" "1" "$(counter)"
grep -q 'dispatch edge (HTTP 530, Cloudflare 1033)' "$work/stderr"
check "diagnostic names the failing ingress" "0" "$?"
run_watchdog
check "two failures do not restart" "0" "$(restarts)"
run_watchdog
check "three dispatch failures restart exactly once" "--user restart pm-tunnel.service" "$(cat "$RESTART_LOG")"
check "restart resets counter" "0" "$(counter)"
check "dispatch probe runs once per cycle" "3" "$(grep -c '^dispatch
  echo "pm-tunnel-watchdog.test.sh: $failures check(s) failed" >&2
  exit 1
fi
echo "pm-tunnel-watchdog.test.sh: all checks passed"
 "$EDGE_LOG")"
check "dispatch probe never uses broker headers or curl defaults" "0" "$(grep -c '^unsafe
  echo "pm-tunnel-watchdog.test.sh: $failures check(s) failed" >&2
  exit 1
fi
echo "pm-tunnel-watchdog.test.sh: all checks passed"
 "$EDGE_LOG")"

# 12. A single failed cycle counts once even if both ingress checks
#     fail. Any subsequent healthy cycle clears the failure.
reset_state
echo 502 >"$EDGE_MODE_FILE"
run_watchdog
check "both hosts failing count once" "1" "$(counter)"
echo 200 >"$EDGE_MODE_FILE"
echo "healthy:200" >"$DISPATCH_MODE_FILE"
run_watchdog
check "dispatch recovers before threshold" "0" "$(counter)"
for sample in "error code: 1016:530" "error code: 1033:502" "redirect:302" "timeout:000"; do
  echo "$sample" >"$DISPATCH_MODE_FILE"
  run_watchdog
  check "no tunnel restart evidence in $sample" "0" "$(counter)"
done
check "unrelated errors never restart the shared tunnel" "0" "$(restarts)"

# 13. Respect disabled edge checks and hosts without a dispatch socket.
reset_state
echo "error code: 1033:530" >"$DISPATCH_MODE_FILE"
render "" "pm-dispatch.socket"
run_watchdog
render "https://queue-broker.example.test/healthz" "pm-aggregator.socket"
run_watchdog
check "disabled dispatch probe makes no request" "0" "$(grep -c '^dispatch
  echo "pm-tunnel-watchdog.test.sh: $failures check(s) failed" >&2
  exit 1
fi
echo "pm-tunnel-watchdog.test.sh: all checks passed"
 "$EDGE_LOG")"
check "disabled dispatch probe never counts" "0" "$(counter)"

if [[ $failures -gt 0 ]]; then
  echo "pm-tunnel-watchdog.test.sh: $failures check(s) failed" >&2
  exit 1
fi
echo "pm-tunnel-watchdog.test.sh: all checks passed"
