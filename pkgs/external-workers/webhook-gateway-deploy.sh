#!/usr/bin/env bash
# Deploys the webhook-gateway Worker whose source lives in
# dezren39/hatch-personal (issue #5767, external-Worker registration
# slice). The worker is dependency-free (no package.json — the source is
# src/ + wrangler.toml only), so the deploy stages the pinned source tree and
# runs `cf deploy`.
#
# Ordering note: the gateway binds to two internal services declared in
# its wrangler.toml — SINK (webhook-gateway-sink) and LEDGER
# (ledger-svc, same repo). Deploy the sink (and ledger-svc) before the
# gateway on a fresh account, or the gateway deploy fails binding
# resolution.
#
# Usage:
#   webhook-gateway-deploy.sh [--dry-run] [--rev <sha>]
#
# --dry-run stages the source and runs `cf deploy --dry-run`
# (validates the converted cf config, uploads nothing, needs no
# credentials — but does need network for the staged npm install).
# A full deploy needs CLOUDFLARE_ACCOUNT_ID (decrypted from sops here,
# like the other cloudflare deploy apps) and a Cloudflare token
# cf can use (CLOUDFLARE_API_TOKEN env or cf auth login).
# Gateway bindings (D1 webhook-gateway, R2 payloads, delivery queue,
# cron) are provisioned out of band and never carried here.
#
# Source overrides (default: the pinned rev in the deploy.nix that
# wraps this script):
#   HATCH_PERSONAL_REPO  owner/repo (default dezren39/hatch-personal)
#   HATCH_PERSONAL_REV   full commit SHA to deploy
#   HATCH_WORKER_PATH    worker dir inside that repo
set -euo pipefail

REPO="${HATCH_PERSONAL_REPO:?HATCH_PERSONAL_REPO must be set by the deploy app}"
PINNED_REV="${HATCH_PERSONAL_REV:?HATCH_PERSONAL_REV must be set by the deploy app}"
SUBPATH="${HATCH_WORKER_PATH:?HATCH_WORKER_PATH must be set by the deploy app}"
WORKER="webhook-gateway"

DRY_RUN=0
REV="$PINNED_REV"
while [ $# -gt 0 ]; do
  case "$1" in
  --dry-run)
    DRY_RUN=1
    shift
    ;;
  --rev)
    REV="${2:?--rev needs a value}"
    shift 2
    ;;
  --rev=*)
    REV="${1#--rev=}"
    shift
    ;;
  -h | --help)
    echo "Usage: $0 [--dry-run] [--rev <sha>]"
    exit 0
    ;;
  *)
    echo "error: unknown argument $1 (usage: $0 [--dry-run] [--rev <sha>])" >&2
    exit 2
    ;;
  esac
done

if [ "$REV" != "$PINNED_REV" ]; then
  echo "warning: deploying $WORKER at $REV, not the pinned $PINNED_REV" >&2
fi

STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
echo "staging $REPO $SUBPATH at $REV ..." >&2
git clone --quiet --filter=blob:none --no-checkout "https://github.com/${REPO}.git" "$STAGE/checkout"
git -C "$STAGE/checkout" sparse-checkout set "$SUBPATH"
git -C "$STAGE/checkout" checkout --quiet "$REV"
WORKDIR="$STAGE/checkout/$SUBPATH"
[ -f "$WORKDIR/wrangler.toml" ] || {
  echo "error: $SUBPATH has no wrangler.toml at $REV" >&2
  exit 1
}


# Converted from wrangler to cf under the wrangler ban (#35124). The
# staged source carries only a wrangler.toml, and cf deploys from a
# cf/config project, so the staged tree is turned into one in place:
# `cf migrate` translates wrangler.toml to cloudflare.config.ts, a
# minimal package.json (cf + @cloudflare/vite-plugin, the dev server
# cf requires before it will build) and vite.config.ts are written,
# and npm installs them. cf migrate leaves a fail-closed `throw` in
# the generated config until its TODOs are resolved; the only TODO
# this flow can resolve itself is the missing package.json (written
# below) — any other TODO aborts the deploy with the TODO named.
prepare_cf_project() {
  # cf migrate exits non-zero when it records follow-up TODOs; the
  # TODO gate below is the authority, so its exit code is not.
  (cd "$WORKDIR" && cf migrate wrangler.toml >/dev/null) || true
  local todos
  todos="$(grep 'TODO(@cloudflare)' "$WORKDIR/cloudflare.config.ts" | grep -v 'package.json' || true)"
  if [ -n "$todos" ]; then
    echo "error: cf migrate left unresolved TODOs for $WORKER; refusing to deploy:" >&2
    echo "$todos" >&2
    exit 1
  fi
  sed -i '/^throw new Error("Migration incomplete\./d' "$WORKDIR/cloudflare.config.ts"
  cat > "$WORKDIR/package.json" <<'EOF'
{
  "name": "external-worker-deploy-stage",
  "private": true,
  "type": "module",
  "devDependencies": {
    "@cloudflare/vite-plugin": "^2.2.3",
    "cf": "1.3.0"
  }
}
EOF
  cat > "$WORKDIR/vite.config.ts" <<'EOF'
import { cloudflare } from "@cloudflare/vite-plugin";

export default {
  plugins: [cloudflare()],
};
EOF
  (cd "$WORKDIR" && npm install --ignore-scripts --no-audit --no-fund >/dev/null)
}

if [ "$DRY_RUN" = 1 ]; then
  prepare_cf_project
  (cd "$WORKDIR" && cf deploy --dry-run)
  exit 0
fi

repo_root="$(git rev-parse --show-toplevel)"
CLOUDFLARE_ACCOUNT_ID="$(sops decrypt --extract '["cloudflare_account_id"]' "${repo_root}/secrets/sops/common/cloudflare.yaml")"
export CLOUDFLARE_ACCOUNT_ID
prepare_cf_project
(cd "$WORKDIR" && cf deploy)
