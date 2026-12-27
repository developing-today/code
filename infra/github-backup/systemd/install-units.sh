#!/usr/bin/env bash
# Install the github-backup user units on this machine.
# Usage: GHB_CODE_DIR=~/git/code ./install-units.sh
# __GB_DIR__ in the unit templates is replaced with this directory's path
# inside the code checkout, so units always run the repo's scripts.
# Command line: no arguments.
if [[ $# -ne 0 ]]; then
  printf 'Unknown argument: %q\n' "$1" >&2
  printf 'Usage: %s (configure the checkout via its path, not arguments)\n' "$0" >&2
  exit 2
fi
set -euo pipefail
# Anchor on the resolved script path (#24250): invoking through a
# symlink must use the real tree, never the symlink's decoy tree.
script_path="$(readlink -f -- "$0" 2>/dev/null)" || script_path=""
if [[ -z $script_path ]]; then
  printf 'install-units.sh: cannot resolve script path\n' >&2
  exit 1
fi
GB_DIR="$(cd "$(dirname "$script_path")/.." && pwd -P)"
UNIT_DIR="$HOME/.config/systemd/user"
# The hosted publisher owns the four verified Drive cold bundles. Do not
# install or re-enable the retired R2 publisher or its local freshness
# probe (which expects the retired R2/D1 backups).
# An existing unmanaged R2 timer needs explicit host retirement after
# hosted Drive verification; the installer does not stop other units.
mkdir -p "$UNIT_DIR"
for u in github-backup-fetch.service github-backup-fetch.timer \
  github-backup-reconcile.service github-backup-reconcile.timer \
  github-backup-drain.service github-backup-drain.timer \
  github-backup-mirror.service github-backup-mirror.timer \
  github-backup-rehost.service github-backup-rehost.timer; do
  sed "s#__GB_DIR__#$GB_DIR#g" "$GB_DIR/systemd/$u" >"$UNIT_DIR/$u"
done
systemctl --user daemon-reload
systemctl --user enable --now github-backup-fetch.timer \
  github-backup-reconcile.timer github-backup-drain.timer \
  github-backup-mirror.timer github-backup-rehost.timer
systemctl --user list-timers 'github-backup-*' --no-pager
