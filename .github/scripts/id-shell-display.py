#!/usr/bin/env python3
"""Smoke-test shipped ID shells with a real PTY or a private Xvfb display.

Run from the repository root in a Linux Fleet job. Use Python 3.11+ and pyte
for terminal capture. Native requires Pillow with XCB, xdotool, xvfb-run,
xauth and a Vulkan driver (lavapipe works). Build the corresponding flake
package, then pass its binary, e.g.

    python3 .github/scripts/id-shell-display.py tui ./result/bin/id-tui-shell
    python3 .github/scripts/id-shell-display.py native ./result/bin/id-native-shell

Each invocation writes the inventory, license ledger and 25 display captures
under fleet-output/. Frames use bundled positive fixtures, never user ROMs.
CLI: {native,tui} BINARY [--output DIRECTORY]. Reject stray arguments and
abbreviated options before opening a display or touching the output directory.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import pty
import re
import select
import subprocess
import sys
import termios
import time


PLATFORMS = Path("pkgs/id-explorer/platforms")
NOTICES = PLATFORMS / "notices"
COUNT = 25


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def fixtures():
    """Choose the first positive fixture per system, independently of the shell."""
    catalog = {}
    for path in sorted(PLATFORMS.glob("fixtures/*/manifest.json")):
        for entry in json.loads(path.read_text()):
            if entry.get("quirks", {}).get("negativeFixture") is True:
                continue
            system = entry["systemId"]
            require(re.fullmatch("[a-z0-9-]+", system), "invalid fixture identifier")
            family = path.parent.name
            key = "chip8-archive" if family == "chip8" else family
            notice = json.loads((NOTICES / f"{key}.json").read_text())
            credit = (
                system,
                entry["title"],
                entry["creator"],
                entry["spdx"],
                notice["attribution"],
                notice["spdx"],
                "--cartridge-notices",
            )
            catalog.setdefault(system, " · ".join(credit))
    require(len(catalog) == COUNT, f"expected {COUNT} positive fixture IDs")
    return catalog


def inventory(binary, out, catalog):
    listing = subprocess.check_output([binary, "--cartridges"], timeout=10)
    rows = listing.decode().splitlines()
    require(len(rows) == 3 and "--cartridge-notices" in rows[0], "bad cartridge usage")
    systems = rows[1].split()
    require(
        len(systems) == COUNT and set(systems) == set(catalog), "incomplete inventory"
    )
    ledger = subprocess.check_output([binary, "--cartridge-notices"], timeout=10)
    require(
        ledger and ledger == (NOTICES / "THIRD_PARTY_NOTICES.md").read_bytes(),
        "packaged notices differ from the repository",
    )
    sections = ledger.decode().split("\n## ")[1:]
    fragments = list(NOTICES.glob("*.json"))
    require(len(sections) == len(fragments) == 22, "incomplete notice ledger")
    for path in fragments:
        notice = json.loads(path.read_text())
        title = f"{notice['systemId']} — {notice['component']}"
        section = [s for s in sections if s.startswith(title + "\n")]
        require(len(section) == 1, f"{path}: missing or duplicated notice")
        require(
            f"- **Attribution:** {notice['attribution']}\n" in section[0]
            and f"- **SPDX:** `{notice['spdx']}`\n" in section[0],
            f"{path}: wrong attribution or license",
        )
    (out / "cartridges.txt").write_bytes(listing)
    (out / "notices.md").write_bytes(ledger)
    print(f"{len(systems)} systems, notices sha256={digest(ledger)}", flush=True)
    return systems


def terminal(binary, system, heading, out):
    import pyte

    master, slave = pty.openpty()
    proc = None
    try:
        termios.tcsetwinsize(slave, (48, 240))
        proc = subprocess.Popen(
            [binary, "--cartridge", system],
            stdin=slave,
            stdout=slave,
            stderr=slave,
            env=dict(os.environ, TERM="xterm-256color", COLORTERM="truecolor"),
        )
        screen = pyte.Screen(240, 48)
        stream = pyte.ByteStream(screen)
        raw = bytearray()

        def read_update(end, expected):
            if proc.poll() is not None or time.monotonic() >= end:
                raise RuntimeError(f"{system}: no {expected}, tail {raw[-240:]!r}")
            if select.select([master], [], [], 0.1)[0]:
                chunk = os.read(master, 65536)
                raw.extend(chunk)
                stream.feed(chunk)

        def wait_for(label):
            end = time.monotonic() + 15
            while label not in " ".join(screen.display[-2:]):
                read_update(end, label)

        wait_for("Playing")
        lines = screen.display
        actual = " ".join(" ".join(lines[:3]).split())
        require(actual == " ".join(heading.split()), f"{system}: bad credit {actual!r}")

        def image_data(display):
            # Check a complete, paused image. A partial PTY read during a
            # palette change can mix two different solid-color frames.
            samples = []
            for y, line in enumerate(display.display[3:-2], 3):
                for x, char in enumerate(line):
                    if char == "▀":
                        cell = display.buffer[y][x]
                        samples.append((x, y, cell.fg, cell.bg))
            colors = {rgb for _, _, fg, bg in samples for rgb in (fg, bg)}
            require(len(samples) >= 50, f"{system}: missing terminal pixels")
            require(
                all(re.fullmatch("[0-9a-fA-F]{6}", c) for c in colors),
                f"{system}: no RGB",
            )
            return samples, colors

        # F2 changes the status *after* the image has been drawn. Some guests
        # need several boot frames. Resume and let them advance if necessary.
        end = time.monotonic() + 15
        while True:
            os.write(master, b"\x1bOQ")  # F2
            wait_for("Paused")
            paused, colors = image_data(screen)
            if len(colors) > 1:
                break
            require(time.monotonic() < end, f"{system}: no multicolor paused frame")
            os.write(master, b"\x1bOQ")
            wait_for("Playing")
            until = time.monotonic() + 0.12
            while time.monotonic() < until:
                read_update(end, "guest boot")
        os.write(master, b"\x1b[15~")  # F5
        wait_for("Paused · Saved")

        # Check the exact bytes a reviewer will download, independently of
        # read chunk boundaries and any state held by the live decoder.
        replay = pyte.Screen(240, 48)
        pyte.ByteStream(replay).feed(bytes(raw))
        require(
            "Paused · Saved" in " ".join(replay.display[-2:]), f"{system}: bad save"
        )
        require(
            " ".join(" ".join(replay.display[:3]).split()) == " ".join(heading.split()),
            f"{system}: bad saved credit",
        )
        saved, colors = image_data(replay)
        require(saved == paused, f"{system}: paused pixels changed")
        pixels = 2 * len(saved)
        os.write(master, b"\x1b")
        require(proc.wait(timeout=10) == 0, f"{system}: terminal exit failed")
        (out / f"{system}.ansi").write_bytes(raw)
        (out / f"{system}.txt").write_text("\n".join(screen.display) + "\n")
        return {"pixels": pixels, "colors": len(colors), "sha256": digest(raw)}
    finally:
        if proc is not None and proc.poll() is None:
            proc.kill()
            proc.wait()
        os.close(master)
        os.close(slave)


def xdotool(*args):
    return subprocess.check_output(
        ["xdotool", *args], text=True, timeout=20
    ).splitlines()


def native(binary, system, out):
    from PIL import Image, ImageChops, ImageGrab

    proc = subprocess.Popen([binary, "--cartridge", system])
    try:
        window = xdotool("search", "--sync", "--onlyvisible", "--pid", str(proc.pid))[0]
        xdotool("windowfocus", "--sync", window)
        geometry = dict(
            line.split("=", 1)
            for line in xdotool("getwindowgeometry", "--shell", window)
        )
        x, y, w, h = (int(geometry[k]) for k in ("X", "Y", "WIDTH", "HEIGHT"))
        require(w >= 640 and h >= 360, f"{system}: unusable window size")

        def capture(previous=None):
            end = time.monotonic() + 25
            while proc.poll() is None and time.monotonic() < end:
                time.sleep(0.15)
                image = ImageGrab.grab(
                    bbox=(x, y, x + w, y + h), xdisplay=os.environ["DISPLAY"]
                )
                title = image.crop((0, 0, w, h // 9))
                footer = image.crop((0, h - h // 9, w, h))
                if (
                    min(
                        len(set(part.convert("L").getdata()))
                        for part in (title, footer)
                    )
                    < 8
                ):
                    continue
                if previous is not None and footer.tobytes() == previous:
                    continue
                # Some fixtures draw only at the edges. Find the whole
                # texture between the captions, excluding window padding.
                band = image.crop((0, h // 9, w, h - h // 9)).convert("RGB")
                clear = Image.new("RGB", band.size, band.getpixel((0, 0)))
                box = ImageChops.difference(band, clear).getbbox()
                if not box or box[3] - box[1] < h * 0.65:
                    continue
                frame = band.crop(box)
                if not any(lo != hi for lo, hi in frame.getextrema()):
                    continue  # e.g. the NES fixture's first three frames
                return image, title, footer.tobytes(), frame
            raise RuntimeError(f"{system}: no rendered heading or responsive caption")

        _, _, playing, _ = capture()
        xdotool("key", "F2")
        capture(playing)
        # Let the render pipeline drain after the first paused caption.
        _, _, paused, frozen = capture(playing)
        xdotool("key", "F5")
        image, title, saved, frame = capture(paused)
        image.save(out / f"{system}.png")
        require(playing != saved, f"{system}: save returned to playing")
        require(frozen.tobytes() == frame.tobytes(), f"{system}: paused pixels changed")
        xdotool("key", "Escape")
        require(proc.wait(timeout=10) == 0, f"{system}: native exit failed")
        return {
            "frame": frame.size,
            "sha256": digest(frame.tobytes()),
            "title_sha256": digest(title.tobytes()),
        }
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("shell", choices=["native", "tui"])
    parser.add_argument("binary", type=Path)
    parser.add_argument("--output", type=Path, default=Path("fleet-output"))
    args = parser.parse_args()
    if args.shell == "native" and not os.environ.get("ID_PRIVATE_DISPLAY"):
        # Keyboard events and captures must stay off the user's desktop.
        env = dict(os.environ, ID_PRIVATE_DISPLAY="1")
        env.pop("WAYLAND_DISPLAY", None)
        env.pop("WAYLAND_SOCKET", None)
        subprocess.run(
            [
                "xvfb-run",
                "-a",
                "-s",
                "-screen 0 1440x1024x24",
                sys.executable,
                *sys.argv,
            ],
            env=env,
            check=True,
        )
        return
    binary = args.binary.resolve(strict=True)
    out = args.output / args.shell
    out.mkdir(parents=True, exist_ok=False)
    catalog = fixtures()
    systems = inventory(binary, out, catalog)
    titles = set()
    with (out / "results.jsonl").open("w") as report:
        for system in systems:
            if args.shell == "native":
                result = native(binary, system, out)
                title = result["title_sha256"]
                require(title not in titles, f"{system}: duplicate native title image")
                titles.add(title)
            else:
                result = terminal(binary, system, catalog[system], out)
            row = json.dumps({"shell": args.shell, "system": system, **result})
            print(row, file=report, flush=True)
            print(row, flush=True)
    print(
        f"{args.shell}: {len(systems)}/{COUNT} rendered, paused, saved and exited cleanly"
    )


if __name__ == "__main__":
    main()
