#!/usr/bin/env bash
set -euo pipefail

# Anchor on the resolved script path (#24251): invoking through a
# symlink must install this tree's payload/units, never a decoy tree's.
script_path="$(readlink -f -- "${BASH_SOURCE[0]}" 2>/dev/null)" || script_path=""
if [[ -z "$script_path" ]]; then
  printf 'cargo-target-janitor: cannot resolve script path\n' >&2
  exit 1
fi
ROOT="$(cd -- "$(dirname -- "$script_path")/.." && pwd -P)"
BIN_DIR="${HOME}/.local/bin"
UNIT_DIR="${XDG_CONFIG_HOME:-${HOME}/.config}/systemd/user"
mkdir -p "$BIN_DIR" "$UNIT_DIR"
install -m 0755 "$ROOT/bin/cargo_target_janitor.py" "$BIN_DIR/cargo-target-janitor"
install -m 0644 "$ROOT/systemd/cargo-target-janitor.service" "$UNIT_DIR/"
install -m 0644 "$ROOT/systemd/cargo-target-janitor.timer" "$UNIT_DIR/"
systemctl --user daemon-reload
systemctl --user enable --now cargo-target-janitor.timer
systemctl --user status cargo-target-janitor.timer --no-pager
