#!/usr/bin/env bash
# Deploys the id-explorer Worker via deploy.mjs (see its header for
# the command line). The Cloudflare API token is resolved by NAME
# (cloudflare.api-token-account-wide) at run time and never printed
# or written to disk. For `deploy.sh secret`, the id web token is
# resolved by name (id-explorer.web-token) the same way.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export CLOUDFLARE_ACCOUNT_ID="234b866b99ce2b142d7963d8d139cbfa"
CLOUDFLARE_API_TOKEN="$(fleet secrets get cloudflare.api-token-account-wide)"
export CLOUDFLARE_API_TOKEN
if [[ "${1:-}" == "secret" ]]; then
  ID_WEB_TOKEN_VALUE="$(fleet secrets get id-explorer.web-token)"
  export ID_WEB_TOKEN_VALUE
fi
exec node deploy.mjs "$@"
