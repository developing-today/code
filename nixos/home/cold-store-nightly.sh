#!/usr/bin/env bash
# cold-store-nightly.sh — materialize runtime credentials, then execute
# the fleet-managed launcher. The launcher fetches origin/main into a
# dedicated checkout, so this scheduled job never reads its script from
# the shared mutable development checkout.
set -euo pipefail

bws_get() {
  local id
  id=$(bws secret list -o json | python3 -c "import json,sys; print([s[\"id\"] for s in json.load(sys.stdin) if s[\"key\"]==\"$1\"][0])")
  bws secret get "$id" -o json | python3 -c 'import json,sys; print(json.load(sys.stdin)["value"])'
}
export CLOUDFLARE_API_TOKEN="$(bws_get cloudflare.api-token-day-to-day)"
export R2_ACCESS_KEY_ID="$(bws_get cloudflare.r2-backups-access-key-id)"
export R2_SECRET_ACCESS_KEY="$(bws_get cloudflare.r2-backups-secret-access-key)"
export TURSO_PLATFORM_API_TOKEN="$(bws_get turso.platform-api-token-muse-cli)"

if [[ -n ${COLD_STORE_LAUNCHER:-} ]]; then
  exec "${COLD_STORE_LAUNCHER}"
fi
exec bash "${HOME}/git/code/pkgs/cold-store-reaper/scripts/nightly-from-main.sh"
