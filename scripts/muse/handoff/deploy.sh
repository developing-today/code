#!/usr/bin/env bash
# Deploy the one-time handoff Worker. Credentials are read from BWS and passed via stdin/env.
set -euo pipefail
set +x

# Resolve the script file itself first (#24011): dirname of the
# invocation path anchors to a symlink's tree, so a symlinked
# invocation would deploy a decoy worker/ beside the link with
# real credentials. Fail closed if unresolvable.
SELF="$(readlink -f -- "$0")" || SELF=""
if [ -z "$SELF" ] || [ ! -f "$SELF" ]; then
  echo "handoff deploy: cannot resolve script path $0" >&2
  exit 1
fi
HERE="$(dirname "$SELF")"
cd "$HERE/worker"

CONFIG_HOME="${XDG_CONFIG_HOME:-$HOME/.config}"
STATE="$CONFIG_HOME/muse-agent-handoff"
BWS_FILE="${BWS_ACCESS_TOKEN_FILE:-$CONFIG_HOME/bitwarden/access-token}"
if [ ! -s "$BWS_FILE" ] && [ -s "$CONFIG_HOME/bws/access-token" ]; then
  BWS_FILE="$CONFIG_HOME/bws/access-token"
fi
mkdir -p "$STATE"
chmod 700 "$STATE"
[ -s "$BWS_FILE" ] || {
  echo "handoff deploy: missing BWS token file at $BWS_FILE" >&2
  exit 1
}
command -v bws >/dev/null || {
  echo "handoff deploy: bws is not on PATH" >&2
  exit 1
}
# cf CLI only (wrangler ban, #35124): prefer the worker's pinned
# package-local cf, fall back to a cf on PATH.
CF_BIN="cf"
if [ -x "$HERE/worker/node_modules/.bin/cf" ]; then
  CF_BIN="$HERE/worker/node_modules/.bin/cf"
fi
command -v "$CF_BIN" >/dev/null || {
  echo "handoff deploy: cf is not on PATH and no package-local cf is installed" >&2
  exit 1
}

umask 077
[ -s "$STATE/admin-token" ] || python3 -c 'import secrets; print(secrets.token_urlsafe(48))' >"$STATE/admin-token"
[ -s "$STATE/encryption-key" ] || python3 -c 'import base64,secrets; print(base64.b64encode(secrets.token_bytes(32)).decode())' >"$STATE/encryption-key"
chmod 600 "$STATE/admin-token" "$STATE/encryption-key"

BWS_ACCESS_TOKEN="$(cat "$BWS_FILE")"
export BWS_ACCESS_TOKEN
CF_TOKEN="$(bws secret list -o json 2>/dev/null | python3 -c '
import json,sys
items=json.load(sys.stdin)
for item in items:
    if item.get("key") == "cloudflare.api-token-day-to-day":
        print(item.get("value",""), end="")
        break
')"
unset BWS_ACCESS_TOKEN
[ -n "$CF_TOKEN" ] || {
  echo "handoff deploy: BWS could not resolve cloudflare.api-token-day-to-day" >&2
  exit 1
}
export CLOUDFLARE_API_TOKEN="$CF_TOKEN"
unset CF_TOKEN

DEPLOY_LOG="$(mktemp)" || DEPLOY_LOG=""
if [ -z "$DEPLOY_LOG" ]; then
  echo "handoff deploy: mktemp failed to create deploy log temp file" >&2
  exit 1
fi
SECRETS_FILE="$(mktemp)" || SECRETS_FILE=""
if [ -z "$SECRETS_FILE" ]; then
  echo "handoff deploy: mktemp failed to create secrets temp file" >&2
  exit 1
fi
trap 'rm -f "$DEPLOY_LOG" "$SECRETS_FILE"' EXIT
# The Worker secrets ride the deploy itself (--secrets-file, a
# mode-0600 temp JSON built from the state files), so the deployed
# version is born carrying both secret bindings; there is no
# post-deploy secret-put step anymore.
python3 - "$STATE/admin-token" "$STATE/encryption-key" >"$SECRETS_FILE" <<'PYEOF2'
import json, sys
admin = open(sys.argv[1]).read().strip()
key = open(sys.argv[2]).read().strip()
print(json.dumps({"ADMIN_TOKEN": admin, "HANDOFF_ENCRYPTION_KEY": key}))
PYEOF2
"$CF_BIN" deploy --secrets-file "$SECRETS_FILE" 2>&1 | tee "$DEPLOY_LOG"
ORIGIN="$(grep -Eo 'https://muse-agent-handoff\.[[:alnum:].-]+\.workers\.dev' "$DEPLOY_LOG" | tail -n 1 || true)"
if [ -z "$ORIGIN" ]; then
  # cf deploy does not print the production workers.dev URL; derive it
  # from the newest version's preview URL (strip the <short-id>- host
  # prefix) read back through the cf API surface.
  PREVIEW="$("$CF_BIN" workers versions list --worker-id muse-agent-handoff 2>/dev/null | python3 -c 'import json,sys
raw = sys.stdin.read()
start = raw.find("[")
end = raw.rfind("]")
versions = json.loads(raw[start:end + 1]) if start >= 0 else []
urls = (versions[0].get("urls") or []) if versions else []
print(urls[0] if urls else "")' || true)"
  if [ -n "$PREVIEW" ]; then
    ORIGIN="$(printf '%s' "$PREVIEW" | sed -E 's#^(https://)[a-f0-9]{8}-#\1#')"
  fi
fi
[ -n "$ORIGIN" ] || {
  echo "handoff deploy: Worker deployed but its workers.dev URL was not detected; copy the URL from cf output and save it to $STATE/origin" >&2
  exit 1
}
printf '%s\n' "$ORIGIN" >"$STATE/origin.tmp"
chmod 600 "$STATE/origin.tmp"
mv -f "$STATE/origin.tmp" "$STATE/origin"
echo "Handoff Worker ready at $ORIGIN"
echo "Generator admin token saved with mode 0600 under $STATE."
echo "Now run: python3 $HERE/create-url.py"
