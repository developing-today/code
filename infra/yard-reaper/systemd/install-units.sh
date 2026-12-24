#!/usr/bin/env bash
set -euo pipefail

# Anchor on the resolved script path (#24251): invoking through a
# symlink must install this tree's payload/units, never a decoy tree's.
script_path="$(readlink -f -- "${BASH_SOURCE[0]}" 2>/dev/null)" || script_path=""
if [[ -z "$script_path" ]]; then
  printf 'yard-reaper: cannot resolve script path\n' >&2
  exit 1
fi
ROOT="$(cd -- "$(dirname -- "$script_path")/.." && pwd -P)"
BIN_DIR="${HOME}/.local/bin"
UNIT_DIR="${XDG_CONFIG_HOME:-${HOME}/.config}/systemd/user"
mkdir -p "$BIN_DIR" "$UNIT_DIR"
install -m 0755 "$ROOT/bin/yard_reaper.py" "$BIN_DIR/yard-reaper"
install -m 0644 "$ROOT/systemd/yard-reaper.service" "$UNIT_DIR/"
install -m 0644 "$ROOT/systemd/yard-reaper.timer" "$UNIT_DIR/"
# The yard reaper runs the cargo-target plan inside every run; the
# standalone janitor service is retired so the cap is enforced by
# exactly one tool (code#7093).
systemctl --user disable --now cargo-target-janitor.timer || true
systemctl --user daemon-reload
systemctl --user enable --now yard-reaper.timer
systemctl --user status yard-reaper.timer --no-pager
