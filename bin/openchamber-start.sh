#!/bin/bash
# Laptop start wrapper for OpenChamber (fleet pattern, mirrors
# the retired bin/muse-proxy-start.sh). The home-manager unit does not exec
# the serve script directly; it execs this wrapper with the serve
# script's store path as $1 (openchamberUnitStart in
# home/common/default.nix).
#
# openchamber#766: OpenChamber attaches to the single standing OpenCode
# server instead of spawning a managed instance. The attach is driven
# entirely by the three exports below. OPENCODE_PASSWORD is the standing
# server's password, read at start time from the server's own state
# file -- it is never in the Nix store, a unit file, or this repo. This
# is the durable form of the hand-applied
# ~/.config/systemd/user/openchamber.service.d/external-opencode.conf
# drop-in. Rollback: revert the unit to exec the serve script directly
# (no exports), daemon-reload, restart openchamber.service.
export HOME=/home/user
export PATH="/run/current-system/sw/bin:$HOME/.local/bin:/usr/local/bin:$PATH"

if [[ $# -ne 1 ]]; then
  echo "openchamber-start: usage: openchamber-start.sh <serve-script>" >&2
  if [[ $# -eq 0 ]]; then
    echo "openchamber-start: no serve script argument given (the unit shim passes openchamberStart)" >&2
  else
    echo "openchamber-start: unexpected argument: $2" >&2
  fi
  exit 2
fi

serve="$1"

# code#16546: a poisoned live OpenCode config silently kills every
# scheduled OpenChamber session. On 2026-11-28 a `git stash pop` left
# unresolved conflict markers in ~/.config/opencode/opencode.jsonc;
# everything after the markers stopped registering and sessions died in
# under a second for ~23h while the task runner logged success. Refuse
# to start against a marked config, mirroring the guard the laptop's
# live start script and deploy-services' openchamber preflight already
# carry (darwin-nix#2352). An absent config passes. The config path is
# overridable via OPENCHAMBER_OPENCODE_CONFIG for tests.
opencode_config="${OPENCHAMBER_OPENCODE_CONFIG:-$HOME/.config/opencode/opencode.jsonc}"
if [[ -r $opencode_config ]] && grep -Eq '^(<<<<<<<|>>>>>>>|=======$)' "$opencode_config"; then
  echo "openchamber-start: $opencode_config contains unresolved conflict markers -- refusing to start OpenChamber against a poisoned OpenCode config (code#16546); resolve the markers first" >&2
  exit 1
fi

# The state path is overridable via OPENCHAMBER_OPENCODE_STATE for tests,
# mirroring the OPENCHAMBER_OPENCODE_CONFIG override above.
state="${OPENCHAMBER_OPENCODE_STATE:-$HOME/.local/state/opencode/service-prod.json}"
if [ ! -r "$state" ]; then
  echo "openchamber-start: $state is not readable -- refusing to start OpenChamber without the standing OpenCode server's state (openchamber#766)" >&2
  exit 1
fi
export OPENCODE_PASSWORD="$(jq -r .password "$state")"
if [ -z "$OPENCODE_PASSWORD" ] || [ "$OPENCODE_PASSWORD" = "null" ]; then
  echo "openchamber-start: no password in $state -- refusing to start OpenChamber unattached (openchamber#766)" >&2
  exit 1
fi
export OPENCODE_HOST="${OPENCODE_HOST:-http://127.0.0.1:13420}"
export OPENCODE_SKIP_START=true

exec "$serve"
