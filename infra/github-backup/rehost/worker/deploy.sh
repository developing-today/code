#!/usr/bin/env bash
# Production releases use
# .github/workflows/fleet-git-rehost-deploy.yml and the shared staged
# exact-commit gate. This local helper is dry-run only.
# Command line: [--dry-run]. Anything else (including no arguments) is a
# usage error (exit 2) before any credential is fetched or cf runs (#3352).
#
# The Cloudflare account token is fetched from the vault by name
# (cloudflare.api-token-account-wide) and piped to cf on stdin
# via pkgs/cf/cf-authed.py; it never lands in an argument, a
# file, or this script's output.
#
# cf has no --var: cloudflare.config.ts stamps the VERSION binding
# from the GITHUB_SHA environment variable (#15793), set below to this
# checkout's HEAD commit.
if [[ $# -ne 1 || ${1:-} != "--dry-run" ]]; then
  echo "Direct Worker deployment is disabled; use the main-push Actions workflow." >&2
  printf 'Usage: %s [--dry-run]\n' "$0" >&2
  exit 2
fi
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
repo_root=$(git rev-parse --show-toplevel)
export GITHUB_SHA="$(git -C "$repo_root" rev-parse HEAD)"
~/tools/fleet secrets get cloudflare.api-token-account-wide |
  python3 "$repo_root/pkgs/cf/cf-authed.py" deploy --dry-run
