#!/usr/bin/env bash
# Install the laptop-db-backup user units on this machine.
# __LDB_DIR__ in the unit templates is replaced with this directory's
# path inside the code checkout, so units always run the repo's
# scripts.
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
if [[ -z "$script_path" ]]; then
  printf 'install-units.sh: cannot resolve script path\n' >&2
  exit 1
fi
LDB_DIR="$(cd "$(dirname "$script_path")/.." && pwd -P)"
UNIT_DIR="$HOME/.config/systemd/user"
mkdir -p "$UNIT_DIR"
for u in laptop-db-backup-pm-projector.service laptop-db-backup-pm-projector.timer laptop-db-backup-fleet-metadata.service laptop-db-backup-fleet-metadata.timer laptop-db-backup-user-prompts.service laptop-db-backup-user-prompts.timer laptop-db-backup-t3code-statev2.service laptop-db-backup-t3code-statev2.timer laptop-db-backup-ready-for-agent.service laptop-db-backup-ready-for-agent.timer; do
  sed "s#__LDB_DIR__#$LDB_DIR#g" "$LDB_DIR/systemd/$u" >"$UNIT_DIR/$u"
done
systemctl --user daemon-reload
systemctl --user enable --now laptop-db-backup-pm-projector.timer laptop-db-backup-fleet-metadata.timer laptop-db-backup-user-prompts.timer laptop-db-backup-t3code-statev2.timer laptop-db-backup-ready-for-agent.timer
systemctl --user list-timers 'laptop-db-backup-*' --no-pager
