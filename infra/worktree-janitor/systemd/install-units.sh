#!/usr/bin/env bash
set -euo pipefail

# Anchor on the resolved script path (#24251): invoking through a
# symlink must install this tree's payload/units, never a decoy tree's.
script_path="$(readlink -f -- "${BASH_SOURCE[0]}" 2>/dev/null)" || script_path=""
if [[ -z $script_path ]]; then
  printf 'worktree-janitor: cannot resolve script path\n' >&2
  exit 1
fi
ROOT="$(cd -- "$(dirname -- "$script_path")/.." && pwd -P)"
BIN_DIR="${HOME}/.local/bin"
UNIT_DIR="${XDG_CONFIG_HOME:-${HOME}/.config}/systemd/user"
mkdir -p "$BIN_DIR" "$UNIT_DIR"
install -m 0755 "$ROOT/bin/worktree_janitor.py" "$BIN_DIR/worktree-janitor"
install -m 0755 "$ROOT/bin/worktree_inventory.py" "$BIN_DIR/worktree-inventory"
install -m 0644 "$ROOT/systemd/worktree-janitor.service" "$UNIT_DIR/"
install -m 0644 "$ROOT/systemd/worktree-janitor.timer" "$UNIT_DIR/"
install -m 0644 "$ROOT/systemd/worktree-inventory.service" "$UNIT_DIR/"
install -m 0644 "$ROOT/systemd/worktree-inventory.timer" "$UNIT_DIR/"
systemctl --user daemon-reload
systemctl --user enable --now worktree-janitor.timer
systemctl --user enable --now worktree-inventory.timer
systemctl --user status worktree-janitor.timer --no-pager
systemctl --user status worktree-inventory.timer --no-pager
