#!/usr/bin/env python3
"""Done checks for the live terminal probe, slice 3d of #14037.

Exit 0 when every check passes. Transcript checks drive `probe.run` with a
scripted terminal and a fake clock; the end-to-end checks run `terminal.py`
on a real pseudo-terminal whose other end answers like a terminal would.

Obligations come from D5 slice 3 §3 (the facts and fallback order) and the
#786 design (one bounded deadline, positive evidence only, conflicts void
the profile, unmatched bytes replayed in order, nothing written to a pipe).

  python3 -I apps/id-graph-poc/check_probe.py
"""

import fcntl
import os
import pty
import random
import select
import struct
import subprocess
import sys
import termios
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import probe  # noqa: E402
import terminal  # noqa: E402
from terminal import kitty  # noqa: E402

FAILURES = []
ESC = b"\x1b"
ST = ESC + b"\\"


def expect(name, got, want):
    if got != want:
        FAILURES.append(f"{name}:\n  got  {got!r}\n  want {want!r}")


# ---------------------------------------------------------------------------
# Replies, as a terminal writes them.


def graphics(ident, ok=True):
    return ESC + b"_Gi=%s;%s" % (ident, b"OK" if ok else b"ENOENT:no") + ST


def decrpm(mode, state):
    return ESC + b"[?%d;%d$y" % (mode, state)


def cell(width, height):
    return ESC + b"[6;%d;%dt" % (height, width)


DA1 = ESC + b"[?62;22c"


def transcript_for(facts):
    """What a terminal holding exactly these facts answers, in query order."""
    return b"".join(reply_parts(facts))


def reply_parts(facts):
    """The same answers, one complete reply per item."""
    out = []
    if facts.get("kitty_graphics"):
        out.append(graphics(b"31"))
        out.append(graphics(b"41", bool(facts.get("png_accepted"))))
    for mode, key in probe.DECRQM_MODES.items():
        out.append(decrpm(mode, 2 if facts.get(key) else 0))
    if facts.get("cell_pixels"):
        out.append(cell(*facts["cell_pixels"]))
    out.append(DA1)
    return out


class Terminal:
    """A scripted terminal: chunks that arrive at set times, on a fake clock."""

    def __init__(self, script):
        self.script = list(script)
        self.now = 0.0
        self.written = []

    def clock(self):
        return self.now

    def write(self, data):
        self.written.append(data)

    def read(self, timeout):
        if self.script and self.script[0][0] <= self.now + timeout:
            at, data = self.script.pop(0)
            self.now = max(self.now, at)
            return data
        self.now += timeout
        return b""


def run(script):
    term = Terminal(script)
    profile, replay = probe.run(term.write, term.read, term.clock)
    return profile, replay, term


def surface(profile):
    return (*kitty.choose_surface(profile), kitty.pointer_mode(profile))


def check_queries():
    term = Terminal([])
    probe.run(term.write, term.read, term.clock)
    expect("one write of every query", term.written, [probe.QUERIES])
    expect("DA1 is the last query", probe.QUERIES.endswith(ESC + b"[c"), True)
    for needle in (
        b"i=31,",
        b"f=100,i=41;",
        b"[?2026$p",
        b"[?1006$p",
        b"[?1003$p",
        b"[?1016$p",
        b"[16t",
    ):
        expect(f"query carries {needle!r}", needle in probe.QUERIES, True)
    expect("probe gives up at the deadline", term.now, probe.DEADLINE)


def check_profiles():
    """Every D5 slice 3 terminal profile is what the probe reads back."""
    for name, (facts, want) in kitty.PROFILES.items():
        if not facts.get("tty"):
            continue
        if facts.get("conflicted"):
            data = graphics(b"31") + decrpm(2026, 1) + decrpm(2026, 0) + DA1
        else:
            data = transcript_for(facts)
        profile, replay, term = run([(0.01, data)])
        expect(f"{name}: surface", surface(profile), want)
        expect(f"{name}: nothing replayed", replay, b"")
        expect(f"{name}: stops at DA1, before the deadline", term.now, 0.01)
        if not facts.get("conflicted"):
            expect(f"{name}: profile", profile, facts)


def check_real_shapes():
    # kitty: every fact, mouse in pixels, answered in one burst.
    kitty_like = (
        graphics(b"31")
        + graphics(b"41")
        + decrpm(2026, 2)
        + decrpm(1006, 2)
        + decrpm(1003, 2)
        + decrpm(1016, 2)
        + cell(10, 21)
        + ESC
        + b"[?62;52;4c"
    )
    profile, replay, _ = run([(0.005, kitty_like)])
    expect(
        "kitty-like: picture with hover", surface(profile), ("picture", None, "hover")
    )
    expect("kitty-like: cell size", profile.get("cell_pixels"), (10, 21))
    # tmux without passthrough: no graphics replies, its own DA1.
    tmux = decrpm(2026, 2) + decrpm(1006, 2) + decrpm(1003, 2) + decrpm(1016, 0)
    tmux += ESC + b"[?1;2c"
    profile, _, _ = run([(0.005, tmux)])
    expect(
        "tmux: floor, no graphics",
        surface(profile),
        ("floor", "no_kitty_graphics", "hover"),
    )
    # A terminal that never answers: lines are not chosen, the floor is.
    profile, replay, term = run([])
    expect(
        "silent: floor, no graphics",
        surface(profile),
        ("floor", "no_kitty_graphics", "keyboard"),
    )
    expect("silent: waited exactly the deadline", term.now, probe.DEADLINE)
    expect("silent: nothing replayed", replay, b"")
    # Permanently set/reset (3, 4) and "not recognised" (0) are not usable.
    for state, want in ((0, False), (1, True), (2, True), (3, False), (4, False)):
        profile, _, _ = run([(0, decrpm(2026, state) + DA1)])
        expect(f"DECRPM state {state}", bool(profile.get("synchronized_output")), want)


def check_input():
    full = transcript_for(kitty.PROFILES["kitty"][0])
    # Keys before, between and after replies come back in order.
    parts = reply_parts(kitty.PROFILES["kitty"][0])
    noisy = b"a" + b"".join(parts[:3]) + b"b\r" + b"".join(parts[3:])
    profile, replay, _ = run([(0.0, noisy[:7]), (0.01, noisy[7:]), (0.02, b"z")])
    expect("interleaved: profile unaffected", profile, kitty.PROFILES["kitty"][0])
    expect("interleaved: keys replayed in order", replay, b"ab\r")
    # Arrow keys are CSI sequences that answer no query: they are input.
    arrows = ESC + b"[A" + ESC + b"[B"
    profile, replay, _ = run([(0.0, arrows + full)])
    expect("arrow keys replayed", replay, arrows)
    expect("arrow keys: profile unaffected", profile, kitty.PROFILES["kitty"][0])
    # Byte-at-a-time arrival gives the same answer as one burst.
    rng = random.Random(14037)
    for trial in range(20):
        data, script, at = noisy, [], 0.0
        while data:
            size = rng.randint(1, 9)
            at += 0.001
            script.append((at, data[:size]))
            data = data[size:]
        profile, replay, _ = run(script)
        expect(f"chunked {trial}: profile", profile, kitty.PROFILES["kitty"][0])
        expect(f"chunked {trial}: replay", replay, b"ab\r")


def check_bad_replies():
    # Malformed: a state out of range, a zero cell size, an unknown image id.
    bad = decrpm(2026, 9) + cell(0, 20) + graphics(b"77") + DA1
    profile, replay, _ = run([(0, bad)])
    expect("malformed: no claims", profile, {"tty": True})
    expect("malformed: handed back as input", replay, bad[: -len(DA1)])
    # Partial: a reply cut off by the deadline is not evidence.
    partial = ESC + b"[?2026;2"
    profile, replay, _ = run([(0, partial)])
    expect("partial: no claim", profile, {"tty": True})
    expect("partial: held bytes replayed at the deadline", replay, partial)
    # Late: an answer after the deadline cannot enable anything.
    profile, replay, _ = run(
        [(probe.DEADLINE + 0.05, transcript_for(kitty.PROFILES["kitty"][0]))]
    )
    expect("late: floor", surface(profile), ("floor", "no_kitty_graphics", "keyboard"))
    # Conflict: two complete, different answers void every claim.
    for name, data in (
        ("graphics", graphics(b"31") + graphics(b"31", ok=False)),
        ("cell size", cell(10, 20) + cell(9, 18)),
        ("mouse", decrpm(1006, 1) + decrpm(1006, 0)),
    ):
        profile, _, _ = run(
            [(0, transcript_for(kitty.PROFILES["kitty"][0])[: -len(DA1)] + data + DA1)]
        )
        expect(
            f"conflict ({name})",
            surface(profile),
            ("floor", "probe_conflicted", "keyboard"),
        )
    # The same answer twice is not a conflict.
    same = graphics(b"31") + graphics(b"31") + DA1
    profile, _, _ = run([(0, same)])
    expect("repeat is not a conflict", profile.get("conflicted"), None)
    # A demux past its deadline passes everything through untouched.
    demux = probe.Demux()
    demux.expire()
    expect("expired demux forwards replies", demux.push(DA1), DA1)


class Pipe:
    def __init__(self):
        self.data = []

    def isatty(self):
        return False

    def write(self, text):
        self.data.append(text)

    def flush(self):
        pass

    def readline(self):
        return ""


def check_pipe():
    out = Pipe()
    expect("pipe: no probe", probe.probe_tty(Pipe(), out), ({}, b""))
    expect("pipe: nothing written by the probe", out.data, [])
    code = terminal.main(["terminal.py"], Pipe(), out)
    text = "".join(out.data)
    expect("pipe: exit 0", code, 0)
    expect("pipe: plain lines, no escapes", "\x1b" in text, False)


# ---------------------------------------------------------------------------
# End to end on a pseudo-terminal.


def read_until(fd, needle, seen, timeout=10.0):
    stop = time.monotonic() + timeout
    while needle not in seen:
        left = stop - time.monotonic()
        if left <= 0:
            return seen, False
        ready, _, _ = select.select([fd], [], [], left)
        if not ready:
            continue
        try:
            chunk = os.read(fd, 65536)
        except OSError:
            return seen, False
        if not chunk:
            return seen, False
        seen += chunk
    return seen, True


def drain(fd, proc, seen, timeout=10.0):
    stop = time.monotonic() + timeout
    while time.monotonic() < stop:
        ready, _, _ = select.select([fd], [], [], 0.05)
        if ready:
            try:
                chunk = os.read(fd, 65536)
            except OSError:
                chunk = b""
            if chunk:
                seen += chunk
                continue
        if proc.poll() is not None:
            break
    return seen


def on_pty(name, answer, keys=b"\n"):
    """Run terminal.py on a pty; `answer` is written once the queries arrive."""
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 100, 0, 0))
    before = termios.tcgetattr(slave)
    proc = subprocess.Popen(
        [sys.executable, "-I", str(HERE / "terminal.py")],
        stdin=slave,
        stdout=slave,
        stderr=subprocess.PIPE,
        close_fds=True,
    )
    seen, ok = read_until(master, ESC + b"[c", b"")
    expect(f"{name}: queries arrive first, once", (ok, seen), (True, probe.QUERIES))
    if answer:
        os.write(master, answer)
    seen, ok = read_until(master, b"\x1b[?1049h", b"")
    expect(f"{name}: drew on the alternate screen", ok, True)
    seen, _ = read_until(master, b"\x1b[H", seen)
    time.sleep(0.2)
    if keys:
        os.write(master, keys)
    seen = drain(master, proc, seen)
    try:
        proc.wait(timeout=10)
    except subprocess.TimeoutExpired:
        proc.kill()
        FAILURES.append(f"{name}: terminal.py did not exit")
    after = termios.tcgetattr(slave)
    err = proc.stderr.read().decode(errors="replace")
    expect(f"{name}: exit 0 ({err.strip()[-200:]})", proc.returncode, 0)
    expect(
        f"{name}: terminal mode restored",
        after[3] & (termios.ICANON | termios.ECHO),
        before[3] & (termios.ICANON | termios.ECHO),
    )
    os.close(master)
    os.close(slave)
    return seen


def check_pty():
    facts = kitty.PROFILES["kitty"][0]
    out = on_pty("kitty pty", transcript_for(facts))
    expect("kitty pty: picture transmitted", b"\x1b_Ga=T" in out, True)
    expect("kitty pty: synchronized redraw", b"\x1b[?2026h" in out, True)
    expect("kitty pty: hover mouse turned on", b"\x1b[?1003h" in out, True)
    expect("kitty pty: picture deleted on exit", b"\x1b_Ga=d,d=I" in out, True)
    expect(
        "kitty pty: every mode turned off",
        out.rstrip(b"\r\n").endswith(b"\x1b[?1049l"),
        True,
    )

    out = on_pty("silent pty", b"")
    expect("silent pty: no picture", b"\x1b_Ga=T" in out, False)
    expect("silent pty: no synchronized output", b"\x1b[?2026h" in out, False)
    expect("silent pty: no mouse modes", b"\x1b[?1000h" in out, False)
    expect("silent pty: floor lines placed", b"\x1b[1;1H" in out, True)

    # An Enter typed while the probe runs is input: the view ends on it.
    facts = kitty.PROFILES["graphics-no-motion"][0]
    replies = transcript_for(facts)
    out = on_pty("typed-ahead pty", b"\n" + replies, keys=b"")
    expect("typed-ahead pty: click mouse only", b"\x1b[?1003h" in out, False)
    expect("typed-ahead pty: torn down", b"\x1b[?1049l" in out, True)


def main():
    check_queries()
    check_profiles()
    check_real_shapes()
    check_input()
    check_bad_replies()
    check_pipe()
    check_pty()
    for failure in FAILURES:
        print("FAIL", failure)
    print(f"{len(FAILURES)} failure(s)")
    return 1 if FAILURES else 0


if __name__ == "__main__":
    sys.exit(main())
