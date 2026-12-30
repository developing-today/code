#!/usr/bin/env python3
"""Run under isolated Xvfb with xclip and xdotool. See README."""
# Desktop Xvfb smoke harness for native `id-study-iced`; invokes no Wasm guest ABI
# exports directly (see `../roc-web-wasm/ABI.md` for `roc-web-wasm` ABI v1).
import json
from pathlib import Path
import subprocess
import sys
import time

if len(sys.argv) != 2:
    sys.exit("usage: python3 smoke-window.py PATH/TO/id-study-iced")

study = Path(__file__).resolve().parents[2] / "apps/study"
deck = study / "examples/si-prefixes.json"


def command(*args):
    return subprocess.check_output(args, timeout=12, text=True).strip()


with subprocess.Popen([sys.argv[1], study / "web/study-web.wasm", deck]) as app:
    try:
        window = command("xdotool", "search", "--sync", "--onlyvisible", "--name", "^ID Study Cards - Iced$").splitlines()[0]
        command("xdotool", "windowfocus", "--sync", window)
        time.sleep(0.6)
        command("xdotool", "key", "--delay", "150", "n", "r", "m", "s")
        time.sleep(0.4)
        progress = json.loads(command("xclip", "-selection", "clipboard", "-o"))
        reviews = progress["reviews"]
        if len(reviews) != 1 or reviews[0]["box"] != 0 or reviews[0]["due_day"] != 1:
            sys.exit("expected one missed review due tomorrow")
        command("xdotool", "windowsize", window, "540", "570")
        time.sleep(0.3)
        command("xdotool", "key", "--delay", "150", "c")
        time.sleep(0.4)
        copied = json.loads(command("xclip", "-selection", "clipboard", "-o"))
        if copied != json.loads(deck.read_text(encoding="utf8")):
            sys.exit("deck did not survive resize")
        print("Iced Xvfb: keyboard-only miss, progress copy, resize and deck copy passed")
    finally:
        if app.poll() is None:
            app.terminate()
