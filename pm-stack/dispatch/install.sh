#!/usr/bin/env bash
# Install/update pm-dispatch on the laptop.
#
# Mirrors the aggregator's install.sh: copies this package to
# ~/pm-stack/dispatch, renders the service env file from
# ~/secrets/pm-stack.sops.yaml (keys by name; values never printed or
# committed), installs the user systemd unit from pm-stack/systemd/
# (fallback hosts only — see MANAGED_UNIT below), restarts ONLY when
# the deployed tree or deployment inputs changed, and fails loudly
# unless /health reports the build version it just deployed. On a
# Nix-managed host the packaged binary is authoritative: this script
# only renders env and restarts when runtime env inputs change; a
# source-only change is reported as needing a NixOS/Home Manager
# activation, never claimed as deployed (#23379).
#
# Secrets layout:
# - From the sops file: github_app_id, github_private_key_base64
#   (rendered into ~/pm-stack/dispatch/.env, mode 600).
# - Queue access (#9028) needs NO secret in the rendered env: dispatch
#   talks to the fleet queue broker (QUEUE_BROKER_URL, rendered below
#   as a plain URL) with the broker token, which stays in its own
#   file ~/.config/queue-broker/token.
# - NOT in sops: DISPATCH_API_TOKEN lives in ~/secrets/dispatch.env
#   (mode 600, laptop-only), which the unit also reads. Its by-name
#   vault home is Bitwarden `pm-dispatch.api-token` (issue #5555) —
#   a rotation updates both places and then restarts
#   pm-dispatch.service: the unit reads this file only at start, so
#   without a restart the service keeps serving the old token and
#   rejects the new one. Recovery: if ~/secrets/dispatch.env is
#   lost, restore DISPATCH_API_TOKEN from the Bitwarden item BEFORE
#   running this script — when the file is absent the script
#   generates a fresh token, which silently desyncs from the vault
#   copy and from every client holding the saved token (they get
#   401s) until the vault and the clients are updated to match.
#   This script
#   ensures that file exists and carries a generated
#   DISPATCH_API_TOKEN when one is absent.
#
# Usage (on the laptop, from the repo checkout):  bash install.sh
set -euo pipefail
# Argument contract (#3352): this script takes no command-line
# arguments; anything given is a usage error before any work runs.
if [ "$#" -gt 0 ]; then
  echo "install.sh: unexpected argument '$1'; usage: bash install.sh" >&2
  exit 2
fi
cd "$(dirname "$0")"
SRC="$PWD"
DST="$HOME/pm-stack/dispatch"
SOPS="$HOME/secrets/pm-stack.sops.yaml"
SECRETS_ENV="$HOME/secrets/dispatch.env"
UNIT_SRC="$HOME/pm-stack/systemd/pm-dispatch.service"
[ -f "$UNIT_SRC" ] || UNIT_SRC="$SRC/../systemd/pm-dispatch.service"
UNIT_DST="$HOME/.config/systemd/user/pm-dispatch.service"
# NixOS/Home Manager-managed host (#23342): the unit path is a symlink
# into the read-only Nix store. Copying the hand-written unit onto it
# follows the symlink and fails (after the env file was rewritten,
# before the restart — leaving the service on stale config). When the
# destination is a symlink, Nix owns the unit AND the packaged binary
# it runs (${pmDispatch}/bin/pm-dispatch, whose wrapper pins
# DISPATCH_BUILD_VERSION to nix-<source-hash>): never write through
# the symlink, never `systemctl enable` it, and never copy the source
# tree as if that updated the running app. Managed mode renders env
# and restarts only when runtime env inputs change. A regular/absent
# destination is the fallback host path and keeps the hand-unit
# install and tree deployment.
MANAGED_UNIT=0
[ -L "$UNIT_DST" ] && MANAGED_UNIT=1
TAILNET_IP="${TAILNET_IP:-100.99.113.103}"
PORT="${DISPATCH_PORT:-4879}"

mkdir -p "$DST" "$HOME/.config/systemd/user" "$HOME/secrets"

# --- Operator secrets file (never printed) ------------------------------
if [ ! -f "$SECRETS_ENV" ]; then
  umask 077
  : >"$SECRETS_ENV"
  chmod 600 "$SECRETS_ENV"
  echo "created $SECRETS_ENV (mode 600)"
fi
if ! grep -q '^DISPATCH_API_TOKEN=' "$SECRETS_ENV"; then
  umask 077
  printf 'DISPATCH_API_TOKEN=%s\n' "$(openssl rand -hex 32)" >>"$SECRETS_ENV"
  chmod 600 "$SECRETS_ENV"
  echo "generated a DISPATCH_API_TOKEN into $SECRETS_ENV (value not printed)"
fi

# --- Change detection + build marker ------------------------------------
DEPLOY_COMMIT="$(git -C "$SRC" rev-parse HEAD 2>/dev/null || true)"
tree_hash() {
  local root="$1"
  (cd "$root" && {
    for f in package.json bun.lock tsconfig.json README.md; do
      [ -f "$f" ] && echo "$f"
    done
    find src test examples -type f 2>/dev/null
  } | LC_ALL=C sort | while IFS= read -r f; do sha256sum "$f"; done | sha256sum | cut -d' ' -f1)
}
SRC_HASH="$(tree_hash "$SRC")"
DST_HASH=""
[ -f "$DST/.deploy-tree-hash" ] && DST_HASH="$(cat "$DST/.deploy-tree-hash")"
# Deployment inputs the tree hash cannot see: the tailnet bind address,
# the SOPS ciphertext, the unit file, and the operator secrets file.
# Hashing file contents keeps the comparison secret-free (a hash is not
# the value, and only 12 chars of it are ever echoed).
deploy_inputs_hash() {
  {
    printf 'TAILNET_IP=%s\n' "$TAILNET_IP"
    if [ -f "$SOPS" ]; then sha256sum "$SOPS"; else echo "sops:absent"; fi
    # The unit file is a deployment input only on fallback hosts; on a
    # managed host Nix owns it and its changes arrive via activation.
    if [ "$MANAGED_UNIT" -eq 1 ]; then
      echo "unit:nix-managed"
    elif [ -f "$UNIT_SRC" ]; then sha256sum "$UNIT_SRC"; else echo "unit:absent"; fi
    if [ -f "$SECRETS_ENV" ]; then sha256sum "$SECRETS_ENV"; else echo "secrets:absent"; fi
  } | sha256sum | cut -d' ' -f1
}
SRC_INPUTS="$(deploy_inputs_hash)"
DST_INPUTS=""
[ -f "$DST/.deploy-inputs-hash" ] && DST_INPUTS="$(cat "$DST/.deploy-inputs-hash")"
BUILD_VERSION="${DEPLOY_COMMIT:-tree:${SRC_HASH}}"
live_version() {
  curl -s --max-time 3 "http://127.0.0.1:${PORT}/health" | bun -e 'const t = await Bun.stdin.text(); try { console.log(JSON.parse(t).version ?? "") } catch { console.log("") }' || true
}
# Managed mode distinguishes env inputs (this script's job) from
# application source (the Nix package's job). CHANGED gates the env
# render + restart in both modes; SOURCE_CHANGED only ever gates the
# tree copy on fallback hosts and the activation notice on managed
# hosts. .deploy-tree-hash records the last source tree this script
# has seen, so the notice fires once per source change.
SOURCE_CHANGED=1
[ "$SRC_HASH" = "$DST_HASH" ] && SOURCE_CHANGED=0
ENV_CHANGED=1
if [ "$SRC_INPUTS" = "$DST_INPUTS" ] && [ -f "$DST/.env" ]; then ENV_CHANGED=0; fi
CHANGED=1
if [ "$MANAGED_UNIT" -eq 1 ]; then
  CHANGED="$ENV_CHANGED"
  if [ "$SOURCE_CHANGED" -eq 1 ]; then
    echo "dispatch source changed (tree ${SRC_HASH:0:12}) but the managed service runs the Nix package, not this checkout - NOT deployed by this script; a NixOS/Home Manager activation is required to update the running app"
  fi
  if [ "$CHANGED" -eq 0 ]; then
    echo "dispatch env inputs unchanged (inputs ${SRC_INPUTS:0:12}) - no env render, no restart; running version is the Nix package's"
  else
    echo "dispatch env inputs changed (tailnet/SOPS/secrets) - re-rendering env and restarting the managed service"
  fi
elif [ "$SRC_HASH" = "$DST_HASH" ] && [ "$SRC_INPUTS" = "$DST_INPUTS" ] && systemctl --user is-active --quiet pm-dispatch.service && [ "$(live_version)" = "$BUILD_VERSION" ]; then
  CHANGED=0
  echo "dispatch unchanged (tree ${SRC_HASH:0:12}, inputs ${SRC_INPUTS:0:12}, version ${BUILD_VERSION}) - no copy, no restart"
elif [ "$SRC_HASH" = "$DST_HASH" ] && [ "$SRC_INPUTS" != "$DST_INPUTS" ]; then
  echo "dispatch tree unchanged but deployment inputs changed (tailnet/SOPS/unit/secrets) - re-rendering env and restarting"
fi

if [ "$CHANGED" -eq 1 ]; then
  if [ "$MANAGED_UNIT" -eq 0 ]; then
    for f in package.json bun.lock tsconfig.json README.md; do
      [ -f "$SRC/$f" ] && cp "$SRC/$f" "$DST/$f"
    done
    rm -rf "$DST/src" "$DST/test" "$DST/examples"
    cp -r "$SRC/src" "$DST/src"
    cp -r "$SRC/test" "$DST/test"
    cp -r "$SRC/examples" "$DST/examples"
  fi

  # Service env: non-secret config + the GitHub App material from
  # sops + the queue broker URL (the broker token stays in its file).
  umask 077
  ENV_FILE="$DST/.env"
  {
    # Managed: the package wrapper pins DISPATCH_BUILD_VERSION to
    # nix-<source-hash> and overrides this file; rendering the
    # checkout commit here would only misstate what is running.
    [ "$MANAGED_UNIT" -eq 1 ] || echo "DISPATCH_BUILD_VERSION=${BUILD_VERSION}"
    echo "DISPATCH_HOSTS=127.0.0.1,${TAILNET_IP}"
    echo "DISPATCH_PORT=${PORT}"
    if [ -f "$SOPS" ] && sops -d --extract '["github_app_id"]' "$SOPS" >/dev/null 2>&1; then
      echo "GITHUB_APP_ID=$(sops -d --extract '["github_app_id"]' "$SOPS")"
      echo "GITHUB_APP_PRIVATE_KEY_BASE64=$(sops -d --extract '["github_private_key_base64"]' "$SOPS")"
    else
      echo "WARNING: github app keys not readable from $SOPS — issue creation will use the gh CLI fallback" >&2
    fi
    echo "QUEUE_BROKER_URL=http://${TAILNET_IP}:4801"
  } >"$ENV_FILE"
  chmod 600 "$ENV_FILE"

  if [ "$MANAGED_UNIT" -eq 1 ]; then
    echo "pm-dispatch.service is Nix-managed ($UNIT_DST -> $(readlink "$UNIT_DST")); not overwriting the managed unit"
  else
    cp "$UNIT_SRC" "$UNIT_DST"
  fi

  if [ "$MANAGED_UNIT" -eq 0 ]; then
    cd "$DST"
    bun install --silent
  fi
  echo "$SRC_INPUTS" >"$DST/.deploy-inputs-hash"
fi
# Record the source tree seen (deployed on fallback, merely noticed
# on managed) so each source change is reported exactly once.
[ "$SOURCE_CHANGED" -eq 1 ] && echo "$SRC_HASH" >"$DST/.deploy-tree-hash"
true

systemctl --user daemon-reload
# Enablement is Nix-owned on a managed host; only the fallback
# hand-installed unit is enabled here.
[ "$MANAGED_UNIT" -eq 1 ] || systemctl --user enable pm-dispatch.service
if [ "$CHANGED" -eq 1 ]; then
  systemctl --user restart pm-dispatch.service
elif ! systemctl --user is-active --quiet pm-dispatch.service; then
  systemctl --user start pm-dispatch.service
fi

# Self-verify. Fallback: poll /health until it reports the deployed
# BUILD_VERSION. Managed: the Nix package version is authoritative
# and is never compared to the checkout commit; only require /health
# to answer with a version.
echo "== verifying deployed version =="
LIVE_VERSION=""
for _ in $(seq 1 15); do
  LIVE_VERSION="$(live_version)"
  if [ "$MANAGED_UNIT" -eq 1 ]; then
    [ -n "$LIVE_VERSION" ] && break
  else
    [ "$LIVE_VERSION" = "$BUILD_VERSION" ] && break
  fi
  sleep 2
done
if [ "$MANAGED_UNIT" -eq 1 ]; then
  if [ -z "$LIVE_VERSION" ]; then
    echo "ERROR: /health did not answer with a version - the managed dispatch is not serving" >&2
    exit 1
  fi
  echo "health version (Nix package, authoritative): ${LIVE_VERSION}"
elif [ "$LIVE_VERSION" != "$BUILD_VERSION" ]; then
  echo "ERROR: /health reports version '${LIVE_VERSION:-<no response>}' but this install deployed '${BUILD_VERSION}' - the running dispatch is NOT the deployed tree" >&2
  exit 1
else
  echo "health version verified: ${LIVE_VERSION}"
fi
echo "== health (loopback) =="
curl -s "http://127.0.0.1:${PORT}/health"
echo
echo "== health (tailnet ${TAILNET_IP}) =="
curl -s "http://${TAILNET_IP}:${PORT}/health"
echo
systemctl --user is-active pm-dispatch.service
