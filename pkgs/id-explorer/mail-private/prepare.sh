#!/usr/bin/env bash
# Usage: bash pkgs/id-explorer/mail-private/prepare.sh (no arguments).
# On a fresh Actions checkout, give cf the same manifest and installation
# in the private Worker directory that it checks for the parent application.
set -euo pipefail
if (( $# != 0 )); then
  echo 'usage: bash pkgs/id-explorer/mail-private/prepare.sh' >&2
  exit 2
fi
if [[ ${GITHUB_ACTIONS:-} != true ]]; then
  echo 'Prepare the private mail Worker on GitHub Actions.' >&2
  exit 1
fi
cd "$(dirname "$0")"
(cd .. && npm install --ignore-scripts --no-audit --no-fund)
# cf 1.3 discovers the Wrangler delegate in the project root. Do not
# overwrite an existing manifest or any other local installation.
for item in package.json node_modules; do
  if [[ ! -L $item || $(readlink "$item") != "../$item" ]]; then
    ln -sT "../$item" "$item"
  fi
done
test -x node_modules/.bin/wrangler
test -x node_modules/.bin/cf
