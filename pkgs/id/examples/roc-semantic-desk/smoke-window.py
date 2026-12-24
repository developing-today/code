#!/usr/bin/env python3
"""Run only on private Xvfb, with xdotool and Pillow installed."""
# Desktop Xvfb smoke harness for native `id-semantic-desk`; invokes no Wasm guest
# ABI exports directly (see `../roc-web-wasm/ABI.md` for `roc-web-wasm` ABI v1).
from pathlib import Path
from PIL import ImageGrab, ImageChops
import os
import subprocess
import sys
import time

if len(sys.argv) != 2:
    sys.exit("usage: python3 smoke-window.py PATH/TO/id-semantic-desk")

apps = Path(__file__).resolve().parents[2] / "apps"


def x(*args):
    return subprocess.check_output(["xdotool", *args], timeout=15, text=True).strip()


def grab():
    return ImageGrab.grab(xdisplay=os.environ["DISPLAY"]).convert("RGB")


def ready(title):
    window = x("search", "--sync", "--onlyvisible", "--name", f"^ID Desk .*{title}$").splitlines()[0]
    x("windowfocus", "--sync", window)
    time.sleep(0.5)
    return window


with subprocess.Popen([sys.argv[1], apps / "study/web/study-web.wasm",
                       apps / "checklist/web/checklist-web.wasm"]) as app:
    try:
        window = ready("Study Cards")
        x("key", "F6")
        if ready("Checklist") != window:
            sys.exit("expected both guests in a single native window")
        before = grab()
        x("key", "F2")
        time.sleep(0.3)
        x("type", "--delay", "40", "add box1 Apples")
        x("key", "Return")
        time.sleep(0.6)
        after = grab()
        # Exclude command input and app bar, require a changed document body.
        body = (0, 155, before.width, before.height)
        if not ImageChops.difference(before, after).crop(body).getbbox():
            sys.exit("expected the table to change after keyboard submission")
        x("key", "F6")
        if ready("Study Cards") != window:
            sys.exit("did not return to original guest")
        print("Native Xvfb: one window, two guests, keyboard command changed body, return switch passed")
    finally:
        if app.poll() is None:
            app.terminate()
