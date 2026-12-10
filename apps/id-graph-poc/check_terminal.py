#!/usr/bin/env python3
"""Done checks for the core app's terminal renderer, slice 3b of #14037.

Exit 0 when every check passes. The thread is the same one slice 3a shows on
the floor and the web page; these checks hold the terminal to D5 slice 3's
renderer obligations and slice 4's label sanitising.

  python3 -I apps/id-graph-poc/check_terminal.py
"""

import base64
import io
import json
import struct
import sys
import threading
import unicodedata
import zlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import core_app  # noqa: E402
import terminal  # noqa: E402
from terminal import ESC, kitty  # noqa: E402

FAILURES = []
VIEWER, FOCUS = "ana", "n-retrieval"
COLS, ROWS = 100, 30


def expect(name, got, want):
    if got != want:
        FAILURES.append(f"{name}:\n  got  {got!r}\n  want {want!r}")


def view(profile, app=None, focus=FOCUS):
    return terminal.thread_view(
        app or core_app.demo_graph(), VIEWER, focus, profile, COLS, ROWS
    )


def decode_png(data):
    """(width, height, pixel bytes) from a PNG this renderer wrote."""
    assert data[:8] == b"\x89PNG\r\n\x1a\n", "not a PNG"
    at, chunks = 8, {}
    while at < len(data):
        (length,) = struct.unpack(">I", data[at : at + 4])
        tag = data[at + 4 : at + 8]
        body = data[at + 8 : at + 8 + length]
        (crc,) = struct.unpack(">I", data[at + 8 + length : at + 12 + length])
        assert zlib.crc32(tag + body) & 0xFFFFFFFF == crc, f"bad CRC on {tag!r}"
        chunks.setdefault(tag, b"")
        chunks[tag] += body
        at += 12 + length
    width, height, depth, colour, *_ = struct.unpack(">IIBBBBB", chunks[b"IHDR"])
    assert (depth, colour) == (8, 2), "expected 8-bit RGB"
    raw = zlib.decompress(chunks[b"IDAT"])
    stride = width * 3 + 1
    rows = [raw[y * stride + 1 : (y + 1) * stride] for y in range(height)]
    return width, height, b"".join(rows)


def picture_payload(text):
    """The PNG carried by the graphics commands in a frame's output."""
    commands, at = [], 0
    while True:
        start = text.find(f"{ESC}_G", at)
        if start < 0:
            break
        end = text.index(f"{ESC}\\", start)
        commands.append(text[start : end + 2])
        at = end + 2
    data = "".join(kitty.parse_command(c)[1] for c in commands)
    return commands, base64.b64decode(data)


def surfaces():
    """Every D5 slice 3 probe profile gets the surface D5 names for it."""
    for name, (profile, expected) in kitty.PROFILES.items():
        v = view(profile)
        expect(f"surface {name}", (v.surface, v.reason, v.pointer), expected)


def lines_are_the_floor():
    """No terminal: the sanitised floor, byte for byte, with no escapes."""
    v = view({})
    out = v.output()
    expect("lines has no escape byte", ESC in out, False)
    expect("lines is the floor", out, "\n".join(v.floor()) + "\n")
    frame = core_app.demo_graph().frame(
        VIEWER, dict(core_app.THREAD_QUERY, focus=FOCUS)
    )
    expect("floor is slice 3a's thread", v.floor(), core_app.d5.tree_lines(frame))
    expect("lines has nothing to tear down", v.teardown(), "")


def floor_on_a_terminal():
    """A terminal without graphics gets the floor on the alternate screen."""
    profile = kitty.PROFILES["tmux-without-passthrough"][0]
    v = view(profile)
    out = v.output()
    expect("floor enters the alternate screen", out.startswith(f"{ESC}[?1049h"), True)
    expect("floor draws no picture", f"{ESC}_G" in out, False)
    for line in v.floor():
        if line[:COLS] not in out:
            FAILURES.append(f"floor line missing on the terminal: {line!r}")


def picture_is_the_projection():
    """The picture is one PNG at the pane's size, drawn on D5's projection."""
    profile = kitty.PROFILES["kitty"][0]
    v = view(profile)
    out = v.output()
    commands, payload = picture_payload(out)
    expect("picture is chunked", len(commands) >= 1, True)
    for index, command in enumerate(commands):
        keys, chunk = kitty.parse_command(command)
        if len(chunk) > kitty.CHUNK:
            FAILURES.append(f"chunk {index} is {len(chunk)} base64 characters")
        expect(f"chunk {index} control keys", "a" in keys, index == 0)
    first = kitty.parse_command(commands[0])[0]
    expect("placed under the text", first.get("z"), "-1")
    expect(
        "placed over the pane", (first.get("c"), first.get("r")), (str(COLS), str(ROWS))
    )
    width, height, pixels = decode_png(payload)
    cw, ch = profile["cell_pixels"]
    expect("picture size", (width, height), (COLS * cw, ROWS * ch))

    def colour_at(point):
        x, y = round(point[0]), round(point[1])
        at = (y * width + x) * 3
        return tuple(pixels[at : at + 3])

    for node in v.frame["nodes"]:
        expect(
            f"dot for {node['id']}",
            colour_at(v.points[node["id"]]),
            terminal.node_colour(node),
        )
    corner = colour_at((1, 1))
    expect("background", corner, terminal.BACKGROUND)
    synced = (terminal.SYNC_BEGIN in out, out.endswith(terminal.SYNC_END))
    expect("synchronized update", synced, (True, True))


def labels_in_cells():
    """Labels sit right of their dots and never overlap each other."""
    profile = kitty.PROFILES["kitty"][0]
    v = view(profile)
    expect("the focus is labelled", FOCUS in v.labels, True)
    taken = {}
    for node_id, (col, row, text) in v.labels.items():
        dot = kitty.cell_of(v.points[node_id], profile)
        expect(f"{node_id} label beside its dot", (row, col), (dot[1], dot[0] + 1))
        for c in range(col, col + len(text)):
            if (c, row) in taken:
                FAILURES.append(f"{node_id} label overlaps {taken[(c, row)]}")
            taken[(c, row)] = node_id
        if f"{ESC}[{row};{col}H{text}" not in v.output():
            FAILURES.append(f"{node_id} label not written at its cell")


def hostile_titles_are_sanitised():
    """A title that tries to drive the terminal reaches it as plain text."""
    app = core_app.demo_graph()
    app.reply(
        "m-evil",
        "chat-message",
        "bo",
        "chat",
        "2026-12-01T09:50:00Z",
        to=FOCUS,
        title="ok\x1b]52;c;cGF3bmVk\x07\x1b[2J\nline two ‮reversed",
    )
    for name in ("pipe", "tmux-without-passthrough", "kitty"):
        v = view(kitty.PROFILES[name][0], app=app)
        text = v.output()
        for bad in ("\x1b]52", "\x07", "‮", "\x1b[2J\n"):
            if bad in text:
                FAILURES.append(f"{name}: {bad!r} reached the terminal")
        for node in v.frame["nodes"]:
            for ch in node["label"]:
                if unicodedata.category(ch) in ("Cc", "Zl", "Zp"):
                    FAILURES.append(f"{name}: control {ord(ch):#x} in a label")
    lines = view({}, app=app).output()
    expect(
        "a hostile label does not break a floor line",
        lines.count("\n"),
        len(view({}, app=app).floor()),
    )


def teardown_restores():
    """Every mode turned on is turned off, newest first, and the image freed."""
    for name in (
        "kitty",
        "graphics-no-motion",
        "graphics-no-mouse",
        "tmux-without-passthrough",
    ):
        profile = kitty.PROFILES[name][0]
        v = view(profile)
        out, down = v.output(), v.teardown()
        for mode in v.modes:
            if mode not in out:
                FAILURES.append(f"{name}: {mode!r} not turned on")
        undo = [kitty.MODE_PAIRS[m] for m in reversed(v.modes)]
        expect(f"{name} modes restored in order", down.endswith("".join(undo)), True)
        if v.surface == "picture":
            expect(
                f"{name} image freed",
                f"{ESC}_Ga=d,d=I,i={kitty.IMAGE_ID},q=2;{ESC}\\" in down,
                True,
            )
        if name == "graphics-no-mouse" and f"{ESC}[?1000h" in out:
            FAILURES.append("mouse reporting turned on without SGR evidence")


def clicks_hit_what_was_drawn():
    """A mouse report on a dot names that node; keyboard-only gets nothing."""
    for name in ("kitty", "ghostty-no-pixels"):
        profile = kitty.PROFILES[name][0]
        v = view(profile)
        for node in v.frame["nodes"]:
            x, y = v.points[node["id"]]
            if profile.get("mouse_pixels"):
                report = f"{ESC}[<0;{int(x) + 1};{int(y) + 1}M"
            else:
                col, row = kitty.cell_of((x, y), profile)
                report = f"{ESC}[<0;{col};{row}M"
            got = v.target(report)
            # A pixel report must name the node itself; a cell report lands
            # on the cell centre and may name a closer neighbour.
            ok = got is not None and got[0] == "node"
            if profile.get("mouse_pixels"):
                ok = got == ("node", node["id"])
            if not ok:
                FAILURES.append(f"{name}: click on {node['id']} hit {got}")
        expect(f"{name} empty corner", v.target(f"{ESC}[<0;1;1M"), None)
    keyboard = view(kitty.PROFILES["graphics-no-mouse"][0])
    node = keyboard.frame["nodes"][0]
    col, row = kitty.cell_of(keyboard.points[node["id"]], keyboard.profile)
    expect(
        "keyboard-only ignores reports", keyboard.target(f"{ESC}[<0;{col};{row}M"), None
    )


def the_edit_shows_up():
    """The terminal draws the live graph: an edit changes the next frame."""
    app = core_app.demo_graph()
    before = view({}, app=app).output()
    app.edit(
        FOCUS, "n-retrieval-2", "2026-12-01T11:00:00Z", "Retrieval practice, revised"
    )
    after = view({}, app=app).output()
    expect("edit changes the frame", before != after, True)
    expect("edited title shown", "Retrieval practice, revised" in after, True)


class FrameServer:
    """A stand-in id-web: answers `POST /api/d5/frame` like the real route."""

    def __init__(self, frames):
        self.frames = frames  # focus -> frame
        self.requests = []
        owner = self

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *args):
                pass

            def do_POST(self):
                body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                owner.requests.append((self.path, body))
                if self.path == "/moved/api/d5/frame":
                    self.send_response(302)
                    self.send_header("Location", "/api/d5/frame")
                    self.end_headers()
                    return
                frame = owner.frames.get(body.get("focus"))
                if self.path != "/api/d5/frame" or frame is None:
                    status, reply = 404, {"ok": False, "error": "focus_unavailable"}
                elif frame == "garbage":
                    status, reply = 200, {"ok": True, "frame": {"nodes": "x"}}
                else:
                    status, reply = 200, {"ok": True, "frame": frame, "floor": []}
                data = json.dumps(reply).encode()
                self.send_response(status)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)

        self.httpd = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.url = f"http://127.0.0.1:{self.httpd.server_address[1]}"
        threading.Thread(target=self.httpd.serve_forever, daemon=True).start()

    def close(self):
        self.httpd.shutdown()
        self.httpd.server_close()


def run(argv):
    out, err = io.StringIO(), io.StringIO()
    saved, sys.stderr = sys.stderr, err
    try:
        code = terminal.main(["terminal.py", *argv], stdin=io.StringIO(), stdout=out)
    finally:
        sys.stderr = saved
    return code, out.getvalue(), err.getvalue()


def server_frame_draws_like_the_local_one():
    """--server draws the frame id-web builds, as the local floor would."""
    app = core_app.demo_graph()
    frame = app.frame(VIEWER, dict(core_app.THREAD_QUERY, focus=FOCUS))
    hostile = json.loads(json.dumps(frame))
    hostile["nodes"][0]["label"] = "ok\x1b]52;c;cGF3bmVk\x07\nline two"
    server = FrameServer({FOCUS: frame, "evil": hostile, "junk": "garbage"})
    try:
        code, out, _ = run(
            ["--server", server.url + "/", "--focus", FOCUS, "--viewer", VIEWER]
        )
        expect("server frame exit", code, 0)
        expect("server frame is the local lines", out, view({}).output())
        expect(
            "server asked once, at the frame route, with focus and viewer",
            server.requests,
            [("/api/d5/frame", {"focus": FOCUS, "viewer": VIEWER})],
        )
        code, out, _ = run(["--server", server.url, "--focus", "evil"])
        expect("hostile server frame exit", code, 0)
        expect(
            "viewer left to the server when not given",
            server.requests[-1][1],
            {"focus": "evil"},
        )
        for bad in ("\x1b", "\x07"):
            if bad in out:
                FAILURES.append(f"server label: {bad!r} reached the terminal")
        for argv, want in (
            (["--server", server.url, "--focus", "nope"], "focus_unavailable"),
            (["--server", server.url, "--focus", "junk"], "frame_malformed"),
            (["--server", server.url + "/moved", "--focus", FOCUS], "http_302"),
            (
                ["--server", "file:///etc/passwd", "--focus", FOCUS],
                "server_url_not_http",
            ),
            (
                ["--server", "http://127.0.0.1:1", "--focus", FOCUS],
                "server_unreachable",
            ),
        ):
            code, out, err = run(argv)
            expect(f"{want} exit", code, 1)
            expect(f"{want} draws nothing", out, "")
            expect(f"{want} named", err.strip(), f"no frame from the server: {want}")
        expect(
            "a redirect is not followed", server.requests[-1][0], "/moved/api/d5/frame"
        )
    finally:
        server.close()
    for argv in (["--server", "http://x"], ["--focus", FOCUS], ["--viewer", VIEWER]):
        code, _, _ = run(argv)
        expect(f"usage for {argv}", code, 2)


def main():
    for check in (
        surfaces,
        lines_are_the_floor,
        floor_on_a_terminal,
        picture_is_the_projection,
        labels_in_cells,
        hostile_titles_are_sanitised,
        teardown_restores,
        clicks_hit_what_was_drawn,
        the_edit_shows_up,
        server_frame_draws_like_the_local_one,
    ):
        try:
            check()
        except Exception as error:  # a crash is a failure, named
            FAILURES.append(f"{check.__name__} raised {type(error).__name__}: {error}")
    for failure in FAILURES:
        print("FAIL", failure)
    print(f"{len(FAILURES)} failure(s)")
    return 1 if FAILURES else 0


if __name__ == "__main__":
    sys.exit(main())
