#!/usr/bin/env python3
"""Slice 3b of #14037: the core app's terminal renderer over the same model.

Stdlib only. It draws the same D5 frame the floor and the web page draw, on
the surface D5 slice 3 (Kitty) chooses from what the terminal confirmed:

- `lines` when there is no terminal: the sanitised floor, no escape bytes;
- `floor` on a terminal that cannot take the picture: the same floor on the
  alternate screen, with the named fallback reason;
- `picture` on a terminal that confirmed Kitty graphics: one PNG drawn here
  on D5's web projection at the pane's pixel size, placed below the text,
  with sanitised labels in the cells beside each dot.

Mouse reports go through D5's SGR parser and hit test, on the same points
the picture was drawn from, so a click lands on the node under it. Every
mode the renderer turns on is turned off again by `teardown`.

The surface choice, chunking, label placement, modes, hit test and label
sanitising are D5's reference code (`kitty_reference.py`,
`conformance_reference.py`), called rather than re-implemented.

  python3 -I apps/id-graph-poc/terminal.py [--profile NAME] [--cols N] [--rows N]

With no --profile it probes the terminal (`probe.py`, slice 3d) and draws on
the surface its answers allow; a pipe gets plain lines and no probe bytes.
A --profile names one of D5 slice 3's profiles in place of the probe.
"""

import os
import struct
import sys
import zlib
from pathlib import Path

_HERE = Path(__file__).resolve().parent
if str(_HERE) not in sys.path:
    sys.path.insert(0, str(_HERE))

import core_app  # noqa: E402  (puts the D5 fixtures on sys.path)
import probe  # noqa: E402
import conformance_reference as d5c  # noqa: E402
import kitty_reference as kitty  # noqa: E402
import web_reference as d5web  # noqa: E402

ESC = "\x1b"
USAGE = "usage: terminal.py [--profile NAME] [--cols N] [--rows N]"
SYNC_BEGIN, SYNC_END = f"{ESC}[?2026h", f"{ESC}[?2026l"
NODE_RADIUS = 6
FOCUS_RADIUS = 8

# The presenter's palette (D5 leaves colour to the renderer).
BACKGROUND = (30, 30, 36)
EDGE = (130, 130, 150)
EDGE_DIM = (70, 70, 82)
NODE = (230, 200, 90)
NODE_DIM = (120, 108, 70)
FOCUS = (255, 120, 80)


def png(width, height, pixels):
    """Encode an RGB pixel buffer (row-major bytes) as a PNG."""

    def chunk(tag, data):
        crc = zlib.crc32(tag + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)

    stride = width * 3
    raw = b"".join(
        b"\x00" + bytes(pixels[y * stride : (y + 1) * stride]) for y in range(height)
    )
    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )


class Raster:
    def __init__(self, width, height, colour):
        self.width, self.height = width, height
        self.pixels = bytearray(bytes(colour) * (width * height))

    def put(self, x, y, colour):
        if 0 <= x < self.width and 0 <= y < self.height:
            at = (y * self.width + x) * 3
            self.pixels[at : at + 3] = bytes(colour)

    def line(self, a, b, colour):
        (ax, ay), (bx, by) = a, b
        steps = int(max(abs(bx - ax), abs(by - ay))) + 1
        for i in range(steps + 1):
            t = i / steps
            self.put(round(ax + t * (bx - ax)), round(ay + t * (by - ay)), colour)

    def disc(self, centre, radius, colour):
        cx, cy = round(centre[0]), round(centre[1])
        for dy in range(-radius, radius + 1):
            for dx in range(-radius, radius + 1):
                if dx * dx + dy * dy <= radius * radius:
                    self.put(cx + dx, cy + dy, colour)


def node_colour(node):
    if node["role"] == "focus":
        return FOCUS
    return NODE_DIM if node["dim"] else NODE


def draw(frame, points, width, height):
    """The picture: edges first, then nodes, so nodes win where they meet."""
    raster = Raster(width, height, BACKGROUND)
    for edge in frame["edges"]:
        colour = EDGE_DIM if edge["dim"] else EDGE
        raster.line(points[edge["source"]], points[edge["target"]], colour)
    for node in frame["nodes"]:
        radius = FOCUS_RADIUS if node["role"] == "focus" else NODE_RADIUS
        raster.disc(points[node["id"]], radius, node_colour(node))
    return png(width, height, raster.pixels)


def clean(frame):
    """The frame with every label made safe to print (D5 slice 4)."""
    return dict(
        frame,
        nodes=[dict(n, label=d5c.sanitise(n["label"])) for n in frame["nodes"]],
    )


class TerminalView:
    """One frame on one terminal: what to write, and what a click hits."""

    def __init__(self, frame, profile, cols, rows):
        self.frame = clean(frame)
        self.profile = profile
        self.cols, self.rows = cols, rows
        self.surface, self.reason = kitty.choose_surface(profile)
        self.pointer = kitty.pointer_mode(profile)
        self.modes = [] if self.surface == "lines" else kitty.session_modes(profile)
        self.points = None
        self.labels = {}
        if self.surface == "picture":
            cw, ch = profile["cell_pixels"]
            self.width, self.height = cols * cw, rows * ch
            self.points = d5web.project(self.frame, self.width, self.height)
            self.labels = kitty.place_labels(
                self.frame, self.points, profile, cols, rows
            )

    def floor(self):
        return d5c.floor_lines(self.frame)

    def output(self):
        """Everything written to draw this frame, as one string."""
        if self.surface == "lines":
            return "\n".join(self.floor()) + "\n"
        parts = list(self.modes)
        synced = bool(self.profile.get("synchronized_output"))
        if synced:
            parts.append(SYNC_BEGIN)
        parts.append(f"{ESC}[2J{ESC}[H")
        if self.surface == "floor":
            parts.extend(
                f"{ESC}[{row};1H{line[: self.cols]}"
                for row, line in enumerate(self.floor()[: self.rows], start=1)
            )
        else:
            payload = draw(self.frame, self.points, self.width, self.height)
            parts.extend(
                kitty.graphics_commands(
                    payload, kitty.IMAGE_ID, 1, self.cols, self.rows, -1
                )
            )
            for node_id in sorted(self.labels):
                col, row, text = self.labels[node_id]
                parts.append(f"{ESC}[{row};{col}H{text}")
        if synced:
            parts.append(SYNC_END)
        return "".join(parts)

    def teardown(self):
        if self.surface == "lines":
            return ""
        images = (kitty.IMAGE_ID,) if self.surface == "picture" else ()
        return "".join(kitty.teardown(self.modes, images))

    def target(self, report):
        """What an SGR mouse report points at on the picture, if anything."""
        if self.surface != "picture" or self.pointer == "keyboard":
            return None
        events = kitty.parse_sgr(report)
        if not events:
            return None
        x, y = kitty.to_pixels(events[-1], self.profile)
        return kitty.hit(self.frame, self.points, x, y, self.profile)


def thread_view(app, viewer, focus, profile, cols=100, rows=30):
    frame = app.frame(viewer, dict(core_app.THREAD_QUERY, focus=focus))
    return TerminalView(frame, profile, cols, rows)


def main(argv, stdin=None, stdout=None):
    stdin = sys.stdin if stdin is None else stdin
    stdout = sys.stdout if stdout is None else stdout
    args = argv[1:]
    options = {"--profile": None, "--cols": None, "--rows": None}
    while args:
        key = args.pop(0)
        if key not in options or not args:
            print(USAGE, file=sys.stderr)
            return 2
        options[key] = args.pop(0)
    name = options["--profile"]
    if name is not None and name not in kitty.PROFILES:
        known = ", ".join(kitty.PROFILES)
        print(f"unknown profile {name}; known: {known}", file=sys.stderr)
        return 2
    replay = b""
    if not stdout.isatty():
        profile = {}
    elif name is not None:
        profile = kitty.PROFILES[name][0]
    else:
        profile, replay = probe.probe_tty(stdin, stdout)
    cols, rows = 100, 30
    if stdout.isatty():
        try:
            size = os.get_terminal_size(stdout.fileno())
        except OSError:
            size = None
        if size and size.columns > 0 and size.lines > 0:
            cols, rows = size.columns, size.lines
    view = thread_view(
        core_app.demo_graph(),
        "ana",
        "n-retrieval",
        profile,
        int(options["--cols"] or cols),
        int(options["--rows"] or rows),
    )
    stdout.write(view.output())
    stdout.flush()
    if view.surface != "lines":
        try:
            # Keys typed during the probe are input like any other: an Enter
            # among them ends the view just as a later one would.
            if b"\r" not in replay and b"\n" not in replay:
                stdin.readline()
        finally:
            stdout.write(view.teardown())
            stdout.flush()
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
