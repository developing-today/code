#!/usr/bin/env bash
# Usage: bash pkgs/id-explorer/mail-private/check.sh (no arguments).
# Shared by the Fleet org-run pre-merge check and the delivery workflow.
set -euo pipefail
if (( $# != 0 )); then
  echo 'usage: bash pkgs/id-explorer/mail-private/check.sh' >&2
  exit 2
fi
if [[ ${GITHUB_ACTIONS:-} != true ]]; then
  echo 'Run the mail checks on GitHub Actions.' >&2
  exit 1
fi
cd "$(dirname "$0")/../../.."
unset CLOUDFLARE_ACCOUNT_ID CLOUDFLARE_API_TOKEN CF_API_TOKEN CF_API_KEY ID_MAIL_MODE
(
  cd pm-stack/console
  npm ci --ignore-scripts --no-fund --no-audit --prefix edge
  (cd edge && npx --no-install tsc --noEmit -p ../tsconfig.json)
  bun test test/mail-notifications.test.ts
)
cd pkgs/id-explorer
bash mail-private/prepare.sh
if [[ -n ${GITHUB_OUTPUT:-} ]]; then
  echo "lock_digest=$(sha256sum package-lock.json | cut -d' ' -f1)" >> "$GITHUB_OUTPUT"
fi
node --experimental-transform-types --test test/mail-*.test.mjs
CHROME_BIN="${CHROME_BIN:-$(command -v google-chrome)}" node --experimental-transform-types --test test/mail-panel-browser.mjs
cd mail-private
node --check release.mjs
for mode in off read-only-v1; do
  echo "Checking private Worker mode $mode"
  export ID_MAIL_MODE="$mode"
  ../node_modules/.bin/cf build
  ../node_modules/.bin/cf workers versions create --worker id-mail-intake --prebuilt --dry-run
  ../node_modules/.bin/cf workers triggers deploy --worker id-mail-intake --prebuilt --dry-run
done
