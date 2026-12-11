#!/usr/bin/env bash
# Install the ChatGPT usage identity importer on the laptop.
# This script accepts no arguments; reject all supplied arguments before
# subprocesses or filesystem writes (#3352 strict operator-script contract).
set -euo pipefail
if [ "$#" -gt 0 ]; then
  printf 'install-laptop.sh: unexpected argument %q; usage: bash install-laptop.sh\n' "$1" >&2
  exit 2
fi

SOURCE_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DEST_DIR="$HOME/atlas/chatgpt-usage-export"
UNIT_DIR="$HOME/.config/systemd/user"
PYTHON_BIN="$(command -v python3 || true)"
if [[ -z $PYTHON_BIN ]]; then
  printf 'install-laptop.sh: python3 not found on PATH\n' >&2
  exit 1
fi

install -d -m 700 "$DEST_DIR/inbox" "$UNIT_DIR"
install -m 0755 "$SOURCE_DIR/chatgpt_usage_export.py" "$DEST_DIR/chatgpt_usage_export.py"
sed "s|@PYTHON@|$PYTHON_BIN|g" "$SOURCE_DIR/chatgpt-usage-export.service" >"$UNIT_DIR/chatgpt-usage-export.service"
install -m 0644 "$SOURCE_DIR/chatgpt-usage-export.timer" "$UNIT_DIR/chatgpt-usage-export.timer"

systemctl --user daemon-reload
systemctl --user enable --now chatgpt-usage-export.timer
printf 'install-laptop: installed; weekly ChatGPT exports go in %s/inbox\n' "$DEST_DIR"
systemctl --user list-timers chatgpt-usage-export.timer --no-pager || true
