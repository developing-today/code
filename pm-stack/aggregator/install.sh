#!/usr/bin/env bash
# Install/update the aggregator on the laptop.
#
# Installs this package directly from the git checkout, renders the
# service env file from ~/secrets/pm-stack.sops.yaml (keys by name;
# values never printed or committed), installs the repository-owned
# user systemd units, and restarts the service ONLY when the checkout
# or deployment inputs changed (#1150). Runtime data stays under
# ~/.local/state/pm-aggregator; the legacy ~/pm-stack/aggregator
# symlink is intentionally left alone as a feed-push compatibility
# bridge until the sandbox deployment is updated and verified.
# The install then fails loudly unless /api/health reports the build
# version it just deployed. Kaneo/Grist stay their own deployments; the
# aggregator only reads them over their local HTTP APIs.
#
# Usage (on the laptop):  bash install.sh
# LAN/tailnet bind is PM_AGG_HOSTS in the rendered env file: loopback +
# the laptop's tailnet address (Drew, 2026-10-25: LAN/tailnet fine,
# public only behind a password — no public route here).
set -euo pipefail
# Argument contract (#3352): this script takes no command-line
# arguments; anything given is a usage error before any work runs.
if [ "$#" -gt 0 ]; then
  echo "install.sh: unexpected argument '$1'; usage: bash install.sh" >&2
  exit 2
fi
cd "$(dirname "$0")"
SRC="$PWD"
EXPECTED_SRC="$HOME/git/code/pm-stack/aggregator"
if [ "$SRC" != "$EXPECTED_SRC" ]; then
  echo "ERROR: run install.sh from the primary checkout at $EXPECTED_SRC (the systemd unit runs that checkout)" >&2
  exit 1
fi
STATE_DIR="$HOME/.local/state/pm-aggregator"
SOPS="$HOME/secrets/pm-stack.sops.yaml"
PROJECTOR_ENV="$HOME/.local/state/pm-projector/.env"
# Resolve the unit against the checkout root via the logical parent of
# $SRC: "$SRC/../systemd" would be resolved by the kernel through the
# package dir itself, so a symlinked package dir (smoke fixture, legacy
# ~/pm-stack bridge) lands in the symlink target's parent instead.
UNIT_SRC="$(dirname "$SRC")/systemd/pm-aggregator.service"
UNIT_DST="$HOME/.config/systemd/user/pm-aggregator.service"
TAILNET_IP="${TAILNET_IP:-100.99.113.103}"
# D1's account ID is a non-secret platform environment value; the
# fleet-platform database ID has one source of truth in the D1 gateway
# manifest. Render both into the service env so the local D1 API client
# does not silently see an unset database ID after the backend flip.
CLOUDFLARE_ACCOUNT_ID="${CLOUDFLARE_ACCOUNT_ID:-$(systemctl --user show-environment | sed -n 's/^CLOUDFLARE_ACCOUNT_ID=//p' | head -n 1)}"
D1_GATEWAY_MANIFEST="$HOME/git/code/pkgs/d1-gateway/worker/wrangler.jsonc"
if [ ! -r "$D1_GATEWAY_MANIFEST" ]; then
  echo "ERROR: cannot read the D1 gateway manifest at $D1_GATEWAY_MANIFEST" >&2
  exit 1
fi
PM_AGG_D1_DATABASE_ID="$(python3 - "$D1_GATEWAY_MANIFEST" <<'PY'
import json
import re
import sys

source = open(sys.argv[1], encoding="utf-8").read()
out = []
in_string = escaped = line_comment = block_comment = False
i = 0
while i < len(source):
    char = source[i]
    following = source[i + 1] if i + 1 < len(source) else ""
    if line_comment:
        if char == "\n":
            line_comment = False
            out.append(char)
        i += 1
        continue
    if block_comment:
        if char == "*" and following == "/":
            block_comment = False
            i += 2
        else:
            i += 1
        continue
    if in_string:
        out.append(char)
        if escaped:
            escaped = False
        elif char == "\\":
            escaped = True
        elif char == '"':
            in_string = False
        i += 1
        continue
    if char == '"':
        in_string = True
        out.append(char)
        i += 1
    elif char == "/" and following == "/":
        line_comment = True
        i += 2
    elif char == "/" and following == "*":
        block_comment = True
        i += 2
    else:
        out.append(char)
        i += 1
if in_string or block_comment:
    raise SystemExit("D1 gateway manifest has an unterminated JSONC token")

jsonc = "".join(out)
# JSONC permits trailing commas. Remove only commas outside strings and
# only when the next non-whitespace token closes an array/object.
normalized = []
in_string = escaped = False
i = 0
while i < len(jsonc):
    char = jsonc[i]
    if in_string:
        normalized.append(char)
        if escaped:
            escaped = False
        elif char == "\\":
            escaped = True
        elif char == '"':
            in_string = False
        i += 1
        continue
    if char == '"':
        in_string = True
        normalized.append(char)
        i += 1
        continue
    if char == ",":
        following = i + 1
        while following < len(jsonc) and jsonc[following].isspace():
            following += 1
        if following < len(jsonc) and jsonc[following] in "]}":
            i += 1
            continue
    normalized.append(char)
    i += 1
manifest = json.loads("".join(normalized))
matches = [
    entry for entry in manifest.get("d1_databases", [])
    if entry.get("database_name") == "fleet-platform"
    and entry.get("binding") == "DB_FLEET_PLATFORM"
]
if len(matches) != 1:
    raise SystemExit("D1 gateway manifest must have exactly one DB_FLEET_PLATFORM/fleet-platform binding")
database_id = matches[0].get("database_id", "")
if not re.fullmatch(r"[a-fA-F0-9]{8}-[a-fA-F0-9]{4}-[a-fA-F0-9]{4}-[a-fA-F0-9]{4}-[a-fA-F0-9]{12}", database_id):
    raise SystemExit("fleet-platform D1 database ID is missing or malformed in the D1 gateway manifest")
print(database_id)
PY
)"
if [[ ! "$CLOUDFLARE_ACCOUNT_ID" =~ ^[a-fA-F0-9]{32}$ ]]; then
  echo "ERROR: CLOUDFLARE_ACCOUNT_ID is unavailable from the process or systemd user environment" >&2
  exit 1
fi
if [[ ! "$PM_AGG_D1_DATABASE_ID" =~ ^[a-fA-F0-9-]{36}$ ]]; then
  echo "ERROR: fleet-platform D1 database ID is missing or malformed in $D1_GATEWAY_MANIFEST" >&2
  exit 1
fi

mkdir -p "$STATE_DIR/snapshots" "$HOME/.config/systemd/user"
chmod 700 "$STATE_DIR"

# --- Change detection + build marker (#1150) ---------------------------
# BUILD_VERSION is what /api/health must report once this deploy is
# live: the source commit when the package sits in a git checkout,
# else the tree hash. The tree hash covers the runtime package inputs;
# the last deployed hash is kept in the state directory so an
# unchanged tree is a true no-op (no dependency install, no restart).
# Deployment inputs that are not in the tree — the tailnet bind address, the SOPS
# env source and the unit file — are hashed separately (see
# deploy_inputs_hash), so rotating a credential or editing the unit is
# a real change instead of a silent no-op.
DEPLOY_COMMIT="$(git -C "$SRC" rev-parse HEAD 2>/dev/null || true)"
tree_hash() {
  local root="$1"
  (cd "$root" && {
    for f in package.json bun.lock tsconfig.json install.sh; do
      [ -f "$f" ] && echo "$f"
    done
    find src test scripts opencode-tools systemd -type f 2>/dev/null
  } | LC_ALL=C sort | while IFS= read -r f; do sha256sum "$f"; done | sha256sum | cut -d' ' -f1)
}
SRC_HASH="$(tree_hash "$SRC")"
DEPLOYED_TREE_HASH=""
[ -f "$STATE_DIR/.deploy-tree-hash" ] && DEPLOYED_TREE_HASH="$(cat "$STATE_DIR/.deploy-tree-hash")"
# Deployment inputs the tree hash cannot see (#1150, Codex P2 on PR 2432):
# TAILNET_IP is rendered into .env, and both the SOPS file and the unit
# are installed verbatim. Hashing the SOPS *ciphertext* and the unit file
# keeps this comparison secret-free (no value is ever decrypted or
# printed here) while making a rotated credential or an edited unit a
# real change. A missing file hashes as "absent" so the first run that
# gains one is also a change.
deploy_inputs_hash() {
  {
    printf 'TAILNET_IP=%s\n' "$TAILNET_IP"
    printf 'CLOUDFLARE_ACCOUNT_ID=%s\n' "$CLOUDFLARE_ACCOUNT_ID"
    printf 'PM_AGG_D1_DATABASE_ID=%s\n' "$PM_AGG_D1_DATABASE_ID"
    printf 'STATE_DIR=%s\n' "$STATE_DIR"
    if [ -f "$SOPS" ]; then sha256sum "$SOPS"; else echo "sops:absent"; fi
    if [ -f "$PROJECTOR_ENV" ]; then sha256sum "$PROJECTOR_ENV"; else echo "projector-env:absent"; fi
    if [ -f "$UNIT_SRC" ]; then sha256sum "$UNIT_SRC"; else echo "unit:absent"; fi
  } | sha256sum | cut -d' ' -f1
}
SRC_INPUTS="$(deploy_inputs_hash)"
DEPLOYED_INPUTS_HASH=""
[ -f "$STATE_DIR/.deploy-inputs-hash" ] && DEPLOYED_INPUTS_HASH="$(cat "$STATE_DIR/.deploy-inputs-hash")"
BUILD_VERSION="${DEPLOY_COMMIT:-tree:${SRC_HASH}}"
live_version() {
  # Parse with bun (already a hard dependency of this script): the API
  # pretty-prints its JSON, so a fixed-string grep for the marker
  # would silently never match (#1150, Codex review on PR 2432).
  curl -s --max-time 3 "http://127.0.0.1:4870/api/health" | bun -e 'const t = await Bun.stdin.text(); try { console.log(JSON.parse(t).version ?? "") } catch { console.log("") }' || true
}
CHANGED=1
if [ "$SRC_HASH" = "$DEPLOYED_TREE_HASH" ] && [ "$SRC_INPUTS" = "$DEPLOYED_INPUTS_HASH" ] && systemctl --user is-active --quiet pm-aggregator.service && [ "$(live_version)" = "$BUILD_VERSION" ]; then
  CHANGED=0
  echo "aggregator unchanged (tree ${SRC_HASH:0:12}, inputs ${SRC_INPUTS:0:12}, version ${BUILD_VERSION}) - no install, no restart"
elif [ "$SRC_HASH" = "$DEPLOYED_TREE_HASH" ] && [ "$SRC_INPUTS" != "$DEPLOYED_INPUTS_HASH" ]; then
  echo "aggregator tree unchanged but deployment inputs changed (tailnet/SOPS/unit) - re-rendering env and restarting"
fi

if [ "$CHANGED" -eq 1 ]; then
  # Service env and runtime data paths. The old ~/pm-stack/aggregator
  # symlink is neither replaced nor removed here; older sandbox feed
  # deployments can keep using it until their update and delivery are
  # verified.
  umask 077
  # Dependencies first, while the old service is still running
  # (CodeRabbit on PR #8765): the migration gate below stops the
  # service, and a failure here must not leave it stopped.
  cd "$SRC"
  bun install --silent
  ENV_FILE="$STATE_DIR/.env"

  # Migration gate for the roadmap-annotations store (#8763; Codex P2
  # and CodeRabbit on PR #8765), BEFORE the env below points the
  # service at the state-dir path: config.ts used to default the
  # store to the service working directory -- this checkout -- so an
  # existing deployment's history can sit at $SRC/roadmap-annotations.json,
  # and the running old process would keep writing there (a first
  # annotation can even create it after any check). Stop the legacy
  # writer unconditionally (when running) before inspecting either
  # store: stopping only in the migration branch left a window where
  # the writer could create a checkout store after the check when the
  # destination already existed, and that file would be orphaned at
  # restart. If the writer cannot be stopped, abort rather than
  # strand a store. Never overwrite an existing destination; the
  # restart after this block starts the service on the new
  # configuration. A failure after the stop restarts the service on
  # a consistent configuration via restore_stopped_service below.
  LEGACY_ANNOTATIONS="$SRC/roadmap-annotations.json"
  ANNOTATIONS_DST="${STATE_DIR}/roadmap-annotations.json"
  STOPPED_FOR_MIGRATION=0
  MIGRATED_ANNOTATIONS=0
  ENV_RENDERED=0
  restore_stopped_service() {
    local rc="$?"
    if [ "$STOPPED_FOR_MIGRATION" -eq 1 ]; then
      echo "WARNING: install failed after stopping pm-aggregator.service; restoring the previous configuration" >&2
      local restart=1
      if [ "$MIGRATED_ANNOTATIONS" -eq 1 ] && [ "$ENV_RENDERED" -eq 0 ]; then
        if ! mv "$ANNOTATIONS_DST" "$LEGACY_ANNOTATIONS" 2>/dev/null; then
          echo "ERROR: could not move the migrated roadmap annotations at $ANNOTATIONS_DST back to $LEGACY_ANNOTATIONS; leaving pm-aggregator.service stopped -- move the file back manually before starting it, so it does not start on a configuration whose store is missing" >&2
          restart=0
        fi
      fi
      rm -f "$ENV_FILE.tmp"
      if [ "$restart" -eq 1 ]; then
        systemctl --user start pm-aggregator.service || true
      fi
    fi
    exit "$rc"
  }
  trap restore_stopped_service EXIT
  if systemctl --user is-active --quiet pm-aggregator.service; then
    if ! systemctl --user stop pm-aggregator.service; then
      echo "ERROR: could not stop pm-aggregator.service; aborting before the roadmap-annotations migration so no store is stranded" >&2
      exit 1
    fi
    STOPPED_FOR_MIGRATION=1
  fi
  if [ -f "$LEGACY_ANNOTATIONS" ] && [ -e "$ANNOTATIONS_DST" ]; then
    echo "WARNING: legacy roadmap annotations at $LEGACY_ANNOTATIONS and an existing $ANNOTATIONS_DST both exist; leaving both untouched -- merge them manually" >&2
  elif [ ! -e "$ANNOTATIONS_DST" ] && [ -f "$LEGACY_ANNOTATIONS" ]; then
    mv "$LEGACY_ANNOTATIONS" "$ANNOTATIONS_DST"
    MIGRATED_ANNOTATIONS=1
    echo "migrated legacy roadmap annotations from $LEGACY_ANNOTATIONS to $ANNOTATIONS_DST"
  fi
  {
    echo "PM_AGG_BUILD_VERSION=${BUILD_VERSION}"
    echo "PM_AGG_SOURCE=live"
    echo "PM_AGG_HOSTS=127.0.0.1,${TAILNET_IP}"
    echo "PM_AGG_FEED_FILE=${STATE_DIR}/fleet-feed.json"
    echo "PM_AGG_COMMENTS_FILE=${STATE_DIR}/comments.json"
    echo "PM_AGG_EVENTS_FILE=${STATE_DIR}/events.json"
    echo "PM_AGG_ACTIVITY_FILE=${STATE_DIR}/activity-ingestion.json"
    echo "PM_AGG_ACTIONS_FILE=${STATE_DIR}/actions.json"
    echo "PM_AGG_REGISTRY_FILE=${STATE_DIR}/registry.json"
    echo "PM_AGG_SNAPSHOTS_DIR=${STATE_DIR}/snapshots"
    echo "PM_AGG_QUOTA_CURRENT_FILE=${STATE_DIR}/quota-current.json"
    echo "PM_AGG_COVERAGE_SNAPSHOT_FILE=${STATE_DIR}/coverage-snapshot.json"
    echo "PM_AGG_ROADMAP_ANNOTATIONS_FILE=${STATE_DIR}/roadmap-annotations.json"
    echo "CLOUDFLARE_ACCOUNT_ID=${CLOUDFLARE_ACCOUNT_ID}"
    echo "PM_AGG_D1_DATABASE_ID=${PM_AGG_D1_DATABASE_ID}"
    # #6815: the four stores that used to be laptop-local files
    # (actions, activity-ingestion, usage snapshots, aa-last-good) are
    # canonical in Turso (src/turso-stores.ts); the local files remain a
    # rebuildable cache. PM_AGG_STORE_BACKEND=file is the rollback.
    echo "PM_AGG_STORE_BACKEND=turso"
    echo "PM_AGG_STORE_WRITER=pm-aggregator.service"
    # CF-5e (#15561): the five push registry tables (push_endpoints,
    # push_preferences, push_item_stages, push_item_stage_events,
    # push_registry_meta) are canonical in D1 fleet-platform; with
    # this rendered the registry and the sender's endpoint lookup run
    # through the D1 client (src/d1-stores.ts), fail-closed. The
    # Turso copy is untouched by the D1 path. Rollback: remove this
    # line (or set it to anything but d1) and re-run install.sh.
    # Refresh-at-flip: run scripts/copy-push-registry-to-d1.ts --copy
    # BEFORE the install that first renders this line, so any Turso
    # writes since the previous copy are in D1 before the restart.
    echo "PM_PUSH_REGISTRY_BACKEND=d1"
    echo "BWS_BIN=/run/current-system/sw/bin/bws"
    echo "BWS_ACCESS_TOKEN_FILE=${HOME}/.config/bws/access-token"
    echo "PM_PROJECTOR_URL=http://127.0.0.1:7801"
    # The hot-list consumer shares only the projector's checkpoint-ack
    # credential, not its webhook secret or GitHub App private key.
    if [ -f "$PROJECTOR_ENV" ]; then
      projector_token_line="$(grep -m 1 '^PM_PROJECTOR_API_TOKEN=' "$PROJECTOR_ENV" || true)"
      if [ -n "$projector_token_line" ]; then printf '%s\n' "$projector_token_line"; fi
    fi
    for key in kaneo_admin_email:KANEO_ADMIN_EMAIL kaneo_admin_password:KANEO_ADMIN_PASSWORD grist_api_key:GRIST_API_KEY; do
      sops_key="${key%%:*}"
      env_name="${key##*:}"
      value="$(sops -d --extract "[\"${sops_key}\"]" "$SOPS")"
      echo "${env_name}=${value}"
    done
  } >"$ENV_FILE.tmp"
  # Render atomically (CodeRabbit on PR #8765): a sops failure mid-render
  # used to leave a truncated .env behind. The restore trap above only
  # restarts the service on the new env once this move has landed.
  mv "$ENV_FILE.tmp" "$ENV_FILE"
  ENV_RENDERED=1
  chmod 600 "$ENV_FILE"

  if [ -L "$UNIT_DST" ]; then
    echo "pm-aggregator.service is symlink-managed at $UNIT_DST; skipping unit copy"
  else
    cp "$UNIT_SRC" "$UNIT_DST"
  fi

  echo "$SRC_HASH" >"$STATE_DIR/.deploy-tree-hash"
  echo "$SRC_INPUTS" >"$STATE_DIR/.deploy-inputs-hash"
fi

# #8570: pm-core owns quota (15m) and fleet-feed (5m) schedules in-process.
# Retire any previously enabled user timers before the aggregator (re)starts,
# so the legacy collector cannot overlap the in-process one.
for RETIRED_TIMER in quota-gatherer.timer fleet-feed-collector.timer; do
  if systemctl --user is-active --quiet "$RETIRED_TIMER"; then
    systemctl --user stop "$RETIRED_TIMER"
  fi
  if systemctl --user is-enabled --quiet "$RETIRED_TIMER"; then
    systemctl --user disable "$RETIRED_TIMER"
  fi
done

systemctl --user daemon-reload
systemctl --user enable pm-aggregator.service
if [ "$CHANGED" -eq 1 ]; then
  systemctl --user restart pm-aggregator.service
  STOPPED_FOR_MIGRATION=0
elif ! systemctl --user is-active --quiet pm-aggregator.service; then
  systemctl --user start pm-aggregator.service
fi

# Self-verify (#1150): poll /api/health until it reports the deployed
# BUILD_VERSION. A mismatch - old process still serving, restart
# failed, wrong tree - fails the install loudly instead of printing a
# health body nobody checks.
echo "== verifying deployed version =="
LIVE_VERSION=""
for _ in $(seq 1 15); do
  LIVE_VERSION="$(live_version)"
  [ "$LIVE_VERSION" = "$BUILD_VERSION" ] && break
  sleep 2
done
if [ "$LIVE_VERSION" != "$BUILD_VERSION" ]; then
  echo "ERROR: /api/health reports version '${LIVE_VERSION:-<no response>}' but this install deployed '${BUILD_VERSION}' - the running aggregator is NOT the deployed tree" >&2
  exit 1
fi
echo "health version verified: ${LIVE_VERSION}"
echo "== health (loopback) =="
curl -s "http://127.0.0.1:4870/api/health"
echo
echo "== health (tailnet ${TAILNET_IP}) =="
curl -s "http://${TAILNET_IP}:4870/api/health"
echo
systemctl --user is-active pm-aggregator.service

# Keep the quota oneshot service available for explicit operator runs, but
# do not install or enable its retired timer.
GATHERER_SVC_SRC="$SRC/systemd/quota-gatherer.service"
if [ -f "$GATHERER_SVC_SRC" ]; then
  # Home-manager hosts manage these units as symlinks into /nix/store
  # (#9586): a plain cp over the symlink aborts the install on the
  # read-only store. Mirror the pm-aggregator unit guard above: skip
  # the copy for symlink-managed destinations and leave those units
  # to the NixOS/home-manager switch.
  GATHERER_SVC_DST="$HOME/.config/systemd/user/quota-gatherer.service"
  if [ -L "$GATHERER_SVC_DST" ]; then
    echo "quota-gatherer.service is symlink-managed at $GATHERER_SVC_DST; skipping unit copy"
  else
    cp "$GATHERER_SVC_SRC" "$GATHERER_SVC_DST"
  fi
  systemctl --user daemon-reload
else
  echo "quota-gatherer service not found — explicit gatherer runs unavailable"
fi
