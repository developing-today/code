#!/usr/bin/env bash
# op-bws-reconcile seat init/cadence hook (#17142).
# Called from Muse's persistent init hook (sandbox-boot-init runs every 5m).
# First eligible invocation runs immediately; successful passes are throttled
# to one per 6h. The runner's shared issue marker arbitrates across seats.
# Argument contract: no arguments. Exit 0 when not due or successfully run;
# exit 1 on runtime failure; exit 2 on any supplied argument.
set -euo pipefail
if [ "$#" -ne 0 ]; then
  echo "op-bws-reconcile-seat-init: usage: $0" >&2
  exit 2
fi

HOME="${HOME:?HOME is required}"
TOOLS="$HOME/tools"
RUNNER="$TOOLS/op_bws_reconcile.py"
STATE="$TOOLS/.op-bws-reconcile-last-success"
LOCK="$TOOLS/.op-bws-reconcile-seat-init.lock"
INTERVAL=21600

[ -x "$RUNNER" ] || exit 0
command -v flock >/dev/null 2>&1 || {
  echo "op-bws-reconcile-seat-init: flock unavailable" >&2
  exit 1
}

exec 9>"$LOCK"
flock -n 9 || exit 0
now=$(date +%s)
last=0
if [ -r "$STATE" ]; then
  read -r last <"$STATE" || last=0
  case "$last" in '' | *[!0-9]*) last=0 ;; esac
fi
[ $((now - last)) -ge "$INTERVAL" ] || exit 0

# Secrets are loaded into the process environment, never passed as arguments.
[ ! -r "$TOOLS/bws-env.sh" ] || source "$TOOLS/bws-env.sh"
[ ! -r "$TOOLS/op-env.sh" ] || source "$TOOLS/op-env.sh"
command -v bws >/dev/null 2>&1 || exit 0
command -v op >/dev/null 2>&1 || exit 0
command -v gh >/dev/null 2>&1 || exit 0

if timeout 3600 python3 "$RUNNER" --apply --seat "${HOSTNAME:-$(hostname)}"; then
  tmp="$STATE.tmp.$$"
  printf '%s\n' "$now" >"$tmp"
  chmod 600 "$tmp"
  mv -f "$tmp" "$STATE"
else
  rc=$?
  echo "op-bws-reconcile-seat-init: pass failed rc=$rc; cadence remains due" >&2
  exit "$rc"
fi
