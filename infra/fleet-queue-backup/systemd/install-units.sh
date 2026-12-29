#!/usr/bin/env bash
# Stage historical units without enabling any retired backup timer.
# __FQ_DIR__ in the unit templates is replaced with this directory's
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
if [[ -z $script_path ]]; then
  printf 'install-units.sh: cannot resolve script path\n' >&2
  exit 1
fi
FQ_DIR="$(cd "$(dirname "$script_path")/.." && pwd -P)"
# Both values must use the same path format even from a subdirectory.
if ! GIT_DIR="$(git -C "$FQ_DIR" rev-parse --path-format=absolute --git-dir 2>/dev/null)" ||
  ! GIT_COMMON_DIR="$(git -C "$FQ_DIR" rev-parse --path-format=absolute --git-common-dir 2>/dev/null)"; then
  echo "fleet-queue-backup: refusing to install from a directory that is not a Git checkout: $FQ_DIR" >&2
  exit 1
fi
if [[ $GIT_DIR != "$GIT_COMMON_DIR" ]]; then
  echo "fleet-queue-backup: refusing to install from a Git worktree: $FQ_DIR" >&2
  echo "Install from a dedicated checkout instead; unit paths must not depend on a removable lane worktree." >&2
  exit 1
fi
UNIT_DIR="$HOME/.config/systemd/user"
mkdir -p "$UNIT_DIR"
for u in fleet-queue-backup-export.service fleet-queue-backup-export.timer \
  fleet-queue-backup-d1-home.service fleet-queue-backup-d1-home.timer \
  fleet-queue-backup-export-d1.service fleet-queue-backup-export-d1.timer; do
  sed "s#__FQ_DIR__#$FQ_DIR#g" "$FQ_DIR/systemd/$u" >"$UNIT_DIR/$u"
done
systemctl --user daemon-reload
# The hosted Drive archive replaced all laptop queue backup schedules.
# Stop only timers, never an already-running backup service or its data.
systemctl --user disable --now \
  fleet-queue-backup-export.timer \
  fleet-queue-backup-export-d1.timer \
  fleet-queue-backup-d1-home.timer
systemctl --user list-timers 'fleet-queue-backup-*' --no-pager
