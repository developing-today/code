#!/usr/bin/env bash
# Install the queue bindings + pool exporter on Drew's laptop (run ON
# the laptop). Copies the exporter next to its output directory,
# renders the systemd user units with the laptop's node path, enables
# the 15-minute timer, and starts one run immediately. Idempotent.
# The bindings/pool source dumps in the destination directory are
# produced by the queue's own tooling — this script does not create
# or overwrite them.
set -euo pipefail
# Argument contract: this script takes no command-line arguments;
# anything given is a usage error before any work runs.
if [ "$#" -gt 0 ]; then
  echo "install-laptop.sh: unexpected argument '$1'; usage: bash install-laptop.sh" >&2
  exit 2
fi

SRC_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DEST_DIR="$HOME/atlas/queue-bindings-export"
UNIT_DIR="$HOME/.config/systemd/user"
NODE_BIN="$(command -v node || true)"

if [[ -z $NODE_BIN ]]; then
  echo "install-laptop: node not found on PATH" >&2
  exit 1
fi

mkdir -p "$DEST_DIR" "$UNIT_DIR"
install -m 0755 "$SRC_DIR/queue-bindings-export.mjs" "$DEST_DIR/queue-bindings-export.mjs"
sed "s|@NODE@|$NODE_BIN|g" "$SRC_DIR/queue-bindings-export.service" >"$UNIT_DIR/queue-bindings-export.service"
install -m 0644 "$SRC_DIR/queue-bindings-export.timer" "$UNIT_DIR/queue-bindings-export.timer"

systemctl --user daemon-reload
systemctl --user enable --now queue-bindings-export.timer
systemctl --user start queue-bindings-export.service || true

echo "install-laptop: installed to $DEST_DIR; timer state:"
systemctl --user list-timers queue-bindings-export.timer --no-pager || true
echo "install-laptop: latest export (if the first run succeeded):"
cat "$DEST_DIR/latest.json" 2>/dev/null || echo "(no latest.json yet — check the source dumps exist in $DEST_DIR and: journalctl --user -u queue-bindings-export.service)"
