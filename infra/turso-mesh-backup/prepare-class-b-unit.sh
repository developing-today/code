#!/usr/bin/env bash
# Prepare a pinned class-B systemd payload. Does not install a service,
# touch secrets, reload systemd, start a backup, or change any timer.
set -euo pipefail
umask 077

if [ "$#" -ne 2 ]; then
  echo "usage: $0 CODE_CHECKOUT FULL_COMMIT_SHA" >&2
  exit 2
fi

checkout="$1"
sha="$2"
if [[ ! $sha =~ ^[a-f0-9]{40}$ ]] ||
  [ "$(git -C "$checkout" rev-parse --verify "${sha}^{commit}")" != "$sha" ]; then
  echo "expected an exact, available git commit" >&2
  exit 2
fi

data_root="${XDG_DATA_HOME:-$HOME/.local/share}/turso-mesh-backup"
case "$data_root" in
/*) ;;
*)
  echo "expected an absolute data directory" >&2
  exit 2
  ;;
esac
if [[ ! $data_root =~ ^/[a-zA-Z0-9_./-]+$ ]]; then
  echo "unsafe path for systemd service rendering" >&2
  exit 2
fi
mkdir -p -- "$data_root"
destination="$data_root/$sha-class-b"
if [ -e "$destination" ] || [ -L "$destination" ]; then
  echo "payload directory already exists; refusing to replace it" >&2
  exit 1
fi

tmp="$(mktemp -d "$data_root/.class-b-stage.XXXXXXXX")"
trap 'rm -rf -- "$tmp"' EXIT
unit="infra/turso-mesh-backup/systemd/turso-mesh-restic-class-b.service"
git -C "$checkout" archive "$sha" pkgs/cold-store-reaper/scripts "$unit" | tar -xf - -C "$tmp"
test -x "$tmp/pkgs/cold-store-reaper/scripts/turso-mesh-export-one.sh"
sed "s|__REPO_DIR__|$destination|g" "$tmp/$unit" >"$tmp/turso-mesh-restic-class-b.service"
mv -T -- "$tmp" "$destination"
printf '%s\n' "$destination/turso-mesh-restic-class-b.service"
