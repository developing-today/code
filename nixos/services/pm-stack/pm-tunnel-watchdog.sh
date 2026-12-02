# pm-tunnel-watchdog — restart pm-tunnel when its edge connections stay
# down (#6992) or stay registered but unroutable (#18494).
#
# Two signals, both counted toward one consecutive-failure counter:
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
#      When the curl config file is absent the end-to-end check is
#      skipped (logged once per run) and the watchdog behaves exactly
#      as the #6992 /ready-only version.
#
# A run passes only when every enabled check passes; a pass resets the
# counter. A run where either check fails counts one failure. Three
# consecutive failures (the timer runs every 2 minutes) restart
# pm-tunnel and reset the counter, so a single blip never restarts it.
#
# Placeholders @curl@, @systemctl@, @readyUrl@, @edgeUrl@ and
# @edgeCurlConfig@ are substituted by the NixOS module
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
    echo "pm-tunnel-watchdog: no readable $edgeCurlConfig; end-to-end check skipped" >&2
  fi
fi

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
