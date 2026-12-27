#!/usr/bin/env bash
# Usage: ensure-gallery.sh (no arguments). Refresh the bundled stock catalog.
set -euo pipefail
if [[ $# -ne 0 ]]; then
  printf 'Usage: ensure-gallery.sh (unexpected argument %s)\n' "$1" >&2
  exit 2
fi
cd "$(dirname "${BASH_SOURCE[0]}")"
for source in generate.mjs web/art.mjs web/assets.mjs web/codec.mjs; do
  if [[ ! -s Gallery.roc || ! -f "$source" || "$source" -nt Gallery.roc ]]; then
    tmp="$(mktemp .Gallery.roc.XXXXXXXX)"
    trap 'rm -f -- "$tmp"' EXIT
    node generate.mjs > "$tmp"
    mv -f -- "$tmp" Gallery.roc
    break
  fi
done
