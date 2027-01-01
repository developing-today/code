# pm-tunnel-watchdog — restart pm-tunnel when its edge connections stay
# down (#6992) or stay registered but unroutable (#18494).
#
# Up to three signals, counted toward one consecutive-failure counter:
#
#   1. cloudflared's own /ready (200 = at least one registered edge
#      connection). pm-tunnel can stay process-alive with no live edge
#      connection: exactly the state in which the edge answered 502 for
#      days while pm-dispatch was healthy (#6992).
#   2. An end-to-end request through a public hostname the tunnel
#      serves (#18494). /ready alone misses the partial state where one
#      connection stays registered but the edge cannot route through
#      it: during the 2026-12-02 queue broker outage (#18484) /ready
#      stayed 200 for ten minutes while the broker's public /healthz
#      timed out. The public names sit behind Cloudflare Access, so
#      the request carries the Access service-token headers from a
#      curl config file (read with -K; the file is rendered by the
#      operator and this script never prints it). Only a 2xx counts as
#      a pass: an Access login redirect or an edge 5xx is a failure.
#      When an edge URL is configured but the curl config file is absent,
#      the end-to-end check fails closed and names the missing config;
#      only an empty edge URL intentionally disables this check.
#
#   3. On hosts with the dispatch socket and edge checks enabled, a
#      separate, anonymous GET through dispatch's public tunnel (#35388).
#      A registered connector and a working queue-broker path do not
#      guarantee that the dispatch hostname routes. Restart for HTTP 530
#      with Cloudflare's 1033 tunnel diagnostic only. Other failures
#      still page through dispatch-health-probe.yml but do not justify
#      bouncing a shared tunnel. Never send the broker Access headers.
#
# Origin sockets (#17145). The tunnel can be fully healthy while the
# socket unit it forwards to has entered the failed state: on
# 2026-11-30 pm-dispatch.socket sat failed (service healthy, all
# connectors ready) and the public path answered 502 until someone
# restarted the socket by hand. A failed socket unit never recovers on
# its own and restarting pm-tunnel cannot help, so every run first
# looks at each enabled origin socket (@originSockets@, space
# separated; empty disables this) and restarts a failed one at once,
# after reset-failed. This repair is separate from the tunnel counter.
#
# A run passes only when every enabled check passes; a pass resets the
# counter. A run where any check fails counts one failure. Three
# consecutive failures (the timer runs every 2 minutes) restart
# pm-tunnel and reset the counter, so a single blip never restarts it.
#
# Placeholders @curl@, @systemctl@, @readyUrl@, @edgeUrl@,
# @edgeCurlConfig@ and @originSockets@ are substituted by the NixOS module
# (nixos/services/pm-stack/default.nix, via lib.replaceStrings on this
# file) and by pm-tunnel-watchdog.test.sh (with stub binaries) — keep
# them intact. An empty @edgeUrl@ disables the end-to-end check.
stateDir="$HOME/.local/state/pm-tunnel-watchdog"
mkdir -p "$stateDir"
countFile="$stateDir/consecutive-failures"
count=0
if [ -f "$countFile" ]; then
  count=$(cat "$countFile")
fi

originSockets="@originSockets@"
for unit in $originSockets; do
  if @systemctl@ --user is-failed --quiet "$unit"; then
    echo "pm-tunnel-watchdog: origin socket $unit is failed; restarting it" >&2
    @systemctl@ --user reset-failed "$unit"
    @systemctl@ --user restart "$unit" ||
      echo "pm-tunnel-watchdog: restarting $unit failed" >&2
  fi
done

failed=""

if ! @curl@ -fsS -m 10 "@readyUrl@" >/dev/null 2>&1; then
  failed="/ready"
fi

edgeUrl="@edgeUrl@"
edgeCurlConfig="@edgeCurlConfig@"
if [ -n "$edgeUrl" ]; then
  if [ -r "$edgeCurlConfig" ]; then
    status=$(@curl@ -sS -o /dev/null -m 20 --max-redirs 0 \
      -w '%{http_code}' -K "$edgeCurlConfig" "$edgeUrl" 2>/dev/null) || status="${status:-000}"
    case "$status" in
    2??) ;;
    *) failed="${failed:+$failed and }end-to-end $edgeUrl (HTTP ${status:-000})" ;;
    esac
  else
    failed="${failed:+$failed and }end-to-end edge probe configuration unavailable"
    echo "pm-tunnel-watchdog: no readable edge probe config; $failed" >&2
  fi
fi

# Public GET only. Disable the user's curlrc, do not follow redirects,
# and cap the body used to disambiguate 1033 from unrelated 530s.
case " $originSockets " in
*" pm-dispatch.socket "*)
  if [ -n "$edgeUrl" ]; then
    response=$(@curl@ -q -sS -m 10 --max-filesize 16384 -w ':%{http_code}' \
      https://dispatch.security.cab/health 2>/dev/null) || response=""
    case "$response" in
    *"error code: 1033"[!0-9]*":530" | *"error code: 1033:530")
      failed="${failed:+$failed and }dispatch edge (HTTP 530, Cloudflare 1033)"
      ;;
    esac
  fi
  ;;
esac

if [ -z "$failed" ]; then
  echo 0 >"$countFile"
  exit 0
fi

count=$((count + 1))
echo "$count" >"$countFile"
echo "pm-tunnel-watchdog: $failed failed ($count consecutive)" >&2
if [ "$count" -ge 3 ]; then
  echo 0 >"$countFile"
  exec @systemctl@ --user restart pm-tunnel.service
fi
