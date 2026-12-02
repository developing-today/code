#!/usr/bin/env bash
# Production releases use
# .github/workflows/fleet-git-rehost-deploy.yml and the shared staged
# exact-commit gate. This local helper is dry-run only.
# Command line: [--dry-run]. Anything else (including no arguments) is a
# usage error (exit 2) before any credential is fetched or wrangler runs (#3352).
#
# The Cloudflare account token is fetched from the vault by name
# (cloudflare.api-token-account-wide) and piped to wrangler on stdin
# via pkgs/cf/wrangler-authed.py; it never lands in an argument, a
# file, or this script's output.
if [[ $# -ne 1 || ${1:-} != "--dry-run" ]]; then
  echo "Direct Worker deployment is disabled; use the main-push Actions workflow." >&2
  printf 'Usage: %s [--dry-run]\n' "$0" >&2
  exit 2
fi
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
repo_root=$(git rev-parse --show-toplevel)
args=(deploy)
# #15793: stamp the deployed commit as the VERSION var; GET /version
# answers it to the edge worker-checks probe.
args+=(--var "VERSION:$(git -C "$repo_root" rev-parse HEAD)")
args+=(--dry-run)
~/tools/fleet secrets get cloudflare.api-token-account-wide |
  python3 "$repo_root/pkgs/cf/wrangler-authed.py" "${args[@]}"
