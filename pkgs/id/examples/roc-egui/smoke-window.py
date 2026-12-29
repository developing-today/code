#!/usr/bin/env python3
"""Usage: python3 smoke-window.py PATH/TO/id-study-egui

Linux smoke oracle. Under an isolated Xvfb display, locate the large teal start
button by color, click it, then require a new set of controls and a changed frame.
The headless Rust widget test checks the actual transition records separately.
"""
# Desktop Xvfb smoke oracle for native `id-study-egui`; invokes no Wasm guest ABI
# exports directly (see `../roc-web-wasm/ABI.md` for `roc-web-wasm` ABI v1).
import os
from pathlib import Path
import subprocess
import sys
import time

if len(sys.argv) != 2 or sys.argv[1].startswith("-"):
    sys.exit("usage: python3 smoke-window.py PATH/TO/id-study-egui")

from PIL import ImageGrab  # noqa: E402


def frame():
    return ImageGrab.grab(xdisplay=os.environ["DISPLAY"]).convert("RGB")


def teal_box(image):
    # Ignore text-sized spans. Accept a small tolerance for GL color conversion.
    longest = (0, 0, 0)
    for y in range(0, image.height, 2):
        first = None
        for x in range(0, image.width, 2):
            r, g, b = image.getpixel((x, y))
            if r < 20 and 90 <= g <= 106 and 83 <= b <= 99:
                if first is None:
                    first = x
                longest = max(longest, (x - first, first, y))
            else:
                first = None
    return longest


binary = Path(sys.argv[1]).resolve(strict=True)
guest = Path(__file__).resolve().parents[2] / "apps/study/web/study-web.wasm"
with subprocess.Popen([str(binary), str(guest)]) as app:
    try:
        deadline = time.monotonic() + 35
        while time.monotonic() < deadline:
            if app.poll() is not None:
                sys.exit("desktop process exited before drawing")
            before = frame()
            width, x, y = teal_box(before)
            if width >= 80:
                break
            time.sleep(0.25)
        else:
            sys.exit("no native start button appeared")
        # Use the lower portion of the solid fill, clear of text and borders.
        subprocess.run(["xdotool", "mousemove", str(x + width // 2), str(y - 4)], check=True)
        time.sleep(0.25)
        subprocess.run(["xdotool", "click", "--delay", "100", "1"], check=True)
        deadline = time.monotonic() + 15
        while time.monotonic() < deadline:
            after = frame()
            if app.poll() is not None:
                sys.exit("desktop process exited after pointer input")
            width2, _, y2 = teal_box(after)
            if width2 >= 80 and abs(y2 - y) > 15:
                print("Xvfb native window: observed load deck -> review controls", y, y2)
                break
            time.sleep(0.25)
        else:
            sys.exit("the native start button did not change to review controls")
    finally:
        if app.poll() is None:
            app.terminate()
