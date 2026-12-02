#!/usr/bin/env python3
"""Slice 3d of #14037: probe the real terminal for D5 slice 3's facts.

Stdlib only. The terminal renderer (`terminal.py`) picks its surface from a
profile. Until now a named profile stood in for the terminal's answers; this
module asks the terminal itself, once, at startup:

| Fact                  | Query                                    |
| --------------------- | ---------------------------------------- |
| `kitty_graphics`      | Kitty graphics `a=q` query, id 31        |
| `png_accepted`        | `a=q,f=100` with a 1x1 PNG, id 41        |
| `synchronized_output` | DECRQM `?2026`                           |
| `mouse_sgr`           | DECRQM `?1006`                           |
| `mouse_any_event`     | DECRQM `?1003`                           |
| `mouse_pixels`        | DECRQM `?1016`                           |
| `cell_pixels`         | `CSI 16 t`, reply `CSI 6 ; h ; w t`      |

The queries and their grammar follow the shared #786 detector in
`pkgs/id/crates/id-worlds/src/world_terminal.rs` (`PROBE_QUERIES`,
`scan_step`, `ProbeDemux`): ids 31 and 41, DECRPM state 1 or 2 counts as
recognised, contradictory complete replies drop every claim, and every byte
that is not a complete matching reply is handed back as user input, in order.
That detector does not yet ask the cell size or the three mouse modes; D5
slice 3 adds them "to the same single-deadline probe", and this module does
so here first.

All queries go out in one write with one 250 ms deadline. Primary device
attributes (`CSI c`) go last: terminals answer in order, so its reply means
every earlier answer has arrived and the probe can stop before the deadline.
Nothing is written at all unless both standard streams are terminals.
"""

import os
import select
import sys
import time

ESC = b"\x1b"
DEADLINE = 0.25  # seconds, the #786 default

PNG_1X1 = (
    b"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA"
    b"60e6kgAAAABJRU5ErkJggg=="
)
GRAPHICS_IDS = {b"31": "kitty_graphics", b"41": "png_accepted"}
DECRQM_MODES = {
    2026: "synchronized_output",
    1006: "mouse_sgr",
    1003: "mouse_any_event",
    1016: "mouse_pixels",
}
QUERIES = b"".join(
    [
        ESC + b"_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA" + ESC + b"\\",
        ESC + b"_Ga=q,t=d,f=100,i=41;" + PNG_1X1 + ESC + b"\\",
    ]
    + [ESC + b"[?%d$p" % mode for mode in DECRQM_MODES]
    + [ESC + b"[16t", ESC + b"[c"]
)

REPLY, UNMATCHED, INCOMPLETE = "reply", "unmatched", "incomplete"


class Evidence:
    """Facts from complete replies. A contradiction voids every claim."""

    def __init__(self):
        self.facts = {}
        self.conflicted = False
        self.attributes = False  # the DA1 sentinel was answered

    def record(self, key, value):
        if key in self.facts and self.facts[key] != value:
            self.conflicted = True
        self.facts[key] = value

    def profile(self):
        if self.conflicted:
            return {"tty": True, "conflicted": True}
        profile = {"tty": True}
        profile.update((key, value) for key, value in self.facts.items() if value)
        return profile


def _decimal(text):
    if not text or not text.isdigit():
        return None
    return int(text)


def _graphics(body, evidence):
    """`G` + `i=ID;OK` or `i=ID;ERROR`: a negative is still a complete reply."""
    if not body.startswith(b"Gi=") or b";" not in body:
        return False
    ident, status = body[3:].split(b";", 1)
    key = GRAPHICS_IDS.get(ident)
    if key is None:
        return False
    evidence.record(key, status == b"OK")
    return True


def _csi(body, final, evidence):
    if final == b"y" and body.startswith(b"?") and body.endswith(b"$"):
        # DECRPM: CSI ? mode ; state $ y. States 1 and 2 are a mode the
        # terminal recognises and can toggle; 0, 3 and 4 are not usable.
        parts = body[1:-1].split(b";")
        if len(parts) != 2:
            return False
        mode, state = _decimal(parts[0].decode()), _decimal(parts[1].decode())
        if mode not in DECRQM_MODES or state is None or state > 4:
            return False
        evidence.record(DECRQM_MODES[mode], state in (1, 2))
        return True
    if final == b"t" and body.startswith(b"6;"):
        parts = body.split(b";")
        if len(parts) != 3:
            return False
        height, width = _decimal(parts[1].decode()), _decimal(parts[2].decode())
        if not height or not width:
            return False
        evidence.record("cell_pixels", (width, height))
        return True
    if final == b"c" and body.startswith(b"?"):
        params = body[1:].split(b";")
        if not all(_decimal(p.decode()) is not None for p in params):
            return False
        evidence.attributes = True
        return True
    return False


def scan_step(data, evidence):
    """Classify the sequence at the start of `data` (world_terminal.rs)."""
    if not data:
        return INCOMPLETE, 0
    if data[:1] != ESC:
        return UNMATCHED, 1
    if len(data) == 1:
        return INCOMPLETE, 0
    introducer = data[1:2]
    if introducer in (b"P", b"_"):
        end = data.find(ESC + b"\\", 2)
        if end < 0:
            return INCOMPLETE, 0
        body = data[2:end]
        matched = introducer == b"_" and _graphics(body, evidence)
        return (REPLY if matched else UNMATCHED), end + 2
    if introducer == b"[":
        final_at = next(
            (i for i in range(2, len(data)) if 0x40 <= data[i] <= 0x7E), None
        )
        if final_at is None:
            return INCOMPLETE, 0
        body, final = data[2:final_at], data[final_at : final_at + 1]
        matched = _csi(body, final, evidence)
        return (REPLY if matched else UNMATCHED), final_at + 1
    return UNMATCHED, 2


class Demux:
    """Streaming split of terminal bytes into replies and user input.

    A possible reply prefix holds back every byte behind it until it completes
    or the deadline expires, so keystrokes are never reordered around a reply.
    After `expire`, bytes pass through untouched: a late reply cannot change
    the profile.
    """

    def __init__(self):
        self.evidence = Evidence()
        self.pending = b""
        self.expired = False

    def push(self, data):
        if self.expired:
            return data
        self.pending += data
        out, at = [], 0
        while at < len(self.pending):
            kind, size = scan_step(self.pending[at:], self.evidence)
            if kind == INCOMPLETE:
                break
            if kind == UNMATCHED:
                out.append(self.pending[at : at + size])
            at += size
        self.pending = self.pending[at:]
        return b"".join(out)

    def expire(self):
        self.expired = True
        held, self.pending = self.pending, b""
        return held

    @property
    def done(self):
        return self.evidence.attributes and not self.pending


def run(write, read, clock=time.monotonic, deadline=DEADLINE):
    """One bounded exchange over injectable I/O.

    `write(bytes)` sends; `read(timeout)` returns what arrived within
    `timeout` seconds (possibly nothing). Returns (profile, replay bytes).
    """
    demux = Demux()
    replay = []
    write(QUERIES)
    stop = clock() + deadline
    while not demux.done:
        left = stop - clock()
        if left <= 0:
            break
        replay.append(demux.push(read(left)))
    replay.append(demux.expire())
    return demux.evidence.profile(), b"".join(replay)


def probe_tty(stdin=None, stdout=None, deadline=DEADLINE):
    """Probe the controlling terminal, restoring its mode before returning.

    Returns (profile, replay). With either stream not a terminal, nothing is
    written and the profile is empty, which is the `lines` surface.
    """
    stdin = sys.stdin if stdin is None else stdin
    stdout = sys.stdout if stdout is None else stdout
    if not (stdin.isatty() and stdout.isatty()):
        return {}, b""
    import termios
    import tty

    fd_in, fd_out = stdin.fileno(), stdout.fileno()
    try:
        saved = termios.tcgetattr(fd_in)
    except termios.error:
        return {}, b""
    stdout.flush()

    def write(data):
        while data:
            data = data[os.write(fd_out, data) :]

    def read(timeout):
        ready, _, _ = select.select([fd_in], [], [], max(timeout, 0))
        return os.read(fd_in, 4096) if ready else b""

    try:
        tty.setcbreak(fd_in, termios.TCSANOW)
        attrs = termios.tcgetattr(fd_in)
        attrs[3] &= ~termios.ECHO
        termios.tcsetattr(fd_in, termios.TCSANOW, attrs)
        return run(write, read, deadline=deadline)
    finally:
        termios.tcsetattr(fd_in, termios.TCSANOW, saved)
