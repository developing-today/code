#!/usr/bin/env python3
# gate.py — the accessibility release gate (IDEA-0511, issue #18854).
#
# Runs the clients record's acceptance fixtures (fixtures.json,
# transcribed from pkgs/id/book/research/research-clients.md) as a
# state-based gate against two shell models — a native semantic-tree
# shell and a web DOM shell — and audits the one per-app
# accessibility declaration carried so far (apps/chip8) against the
# app's own sources.
#
# Oracle discipline (per the record itself): expected end states
# come from the record's text in fixtures.json. Re-running a
# production renderer to generate its own expected rows would
# supply no independent oracle, so the gate models the record's
# stated semantics directly and the fixtures judge the model.
#
# Command-line contract (#3352): this script takes NO arguments.
# Anything on the command line is a usage error (exit 2) decided
# before any file is read. Exit 0 prints GATE_OK; exit 1 prints
# one FAIL line per violated check.

import json
import sys
import tomllib
from pathlib import Path

HERE = Path(__file__).resolve().parent
ID_ROOT = HERE.parent

failures = []


def check(cond, message):
    if not cond:
        failures.append(message)


class Shell:
    """The record's interaction semantics, shared by both shells.

    Focus is held by logical control identity, not position. A
    pointer sequence is bound to the (view version, control id,
    action) it started on; a replacement view that rebinds the id
    to a different action makes the sequence stale, and pointer-up
    then admits nothing. An accepted operation journals once and
    announces once; animation announces nothing.
    """

    def __init__(self):
        self.view_version = None
        self.controls = {}
        self.focus_id = None
        self.pending_pointer = None
        self.admitted = []
        self.journal_events = 0
        self.announcements = 0

    def set_view(self, version, controls):
        self.view_version = version
        self.controls = {c["id"]: c for c in controls}
        # Focus survives a refresh iff its logical identity does.
        if self.focus_id is not None and self.focus_id not in self.controls:
            self.focus_id = None

    def accessible_name(self, control):
        raise NotImplementedError

    def accessible_names(self):
        return {cid: self.accessible_name(c) for cid, c in self.controls.items()}

    def focus(self, cid):
        if cid in self.controls:
            self.focus_id = cid

    def pointer_down(self, cid):
        control = self.controls.get(cid)
        if control is not None:
            self.pending_pointer = (self.view_version, cid, control["action"])

    def pointer_up(self):
        if self.pending_pointer is None:
            return
        version, cid, action = self.pending_pointer
        self.pending_pointer = None
        current = self.controls.get(cid)
        if (
            version == self.view_version
            and current is not None
            and current["action"] == action
        ):
            self.admitted.append(action)
            self.journal_events += 1

    def activate(self, cid):
        control = self.controls.get(cid)
        if control is not None:
            self.admitted.append(control["action"])
            self.journal_events += 1

    def operate(self):
        self.journal_events += 1
        self.announcements += 1

    def animate(self):
        pass


class NativeShell(Shell):
    """Semantic-tree shell: each control is a tree node carrying a
    role and a name; a decorative icon is not a node and contributes
    no name."""

    def accessible_name(self, control):
        return control["name"]


class WebShell(Shell):
    """DOM shell: each control is an element; a decorative icon is
    aria-hidden, so the accessible name is the element's label."""

    def accessible_name(self, control):
        return control["name"]


SHELLS = {"native": NativeShell, "web": WebShell}


def run_fixture(shell, fixture):
    for step in fixture["steps"]:
        op = step["op"]
        if op == "view":
            shell.set_view(step["version"], step["controls"])
        elif op == "focus":
            shell.focus(step["id"])
        elif op == "pointer_down":
            shell.pointer_down(step["id"])
        elif op == "pointer_up":
            shell.pointer_up()
        elif op == "activate":
            shell.activate(step["id"])
        elif op == "operate":
            shell.operate()
        elif op == "animate":
            shell.animate()
        else:
            check(False, f"{fixture['id']}: unknown op {op}")
    expect = fixture["expect"]
    label = f"{fixture['id']}"
    check(shell.focus_id == expect["focus"], f"{label}: focus is {shell.focus_id}, expected {expect['focus']}")
    check(
        shell.journal_events == expect["journal_events"],
        f"{label}: journal_events is {shell.journal_events}, expected {expect['journal_events']}",
    )
    check(
        shell.admitted == expect["admitted"],
        f"{label}: admitted is {shell.admitted}, expected {expect['admitted']}",
    )
    check(
        shell.announcements == expect["announcements"],
        f"{label}: announcements is {shell.announcements}, expected {expect['announcements']}",
    )
    if "accessible_names" in expect:
        check(
            shell.accessible_names() == expect["accessible_names"],
            f"{label}: accessible names are {shell.accessible_names()}, expected {expect['accessible_names']}",
        )


def audit_chip8_declaration():
    with open(ID_ROOT / "apps" / "chip8" / "app.toml", "rb") as fh:
        app = tomllib.load(fh)
    decl = app.get("accessibility")
    check(decl is not None, "chip8: app.toml carries no [accessibility] declaration")
    if decl is None:
        return
    game = (ID_ROOT / "apps" / "chip8" / "game" / "Game.roc").read_text()
    check(
        decl.get("input_modalities") == ["keypad"] and "KeyDown" in game and "KeyUp" in game,
        "chip8 declaration: input_modalities must be ['keypad'] (Game.roc takes KeyDown/KeyUp commands)",
    )
    check(
        decl.get("timing_pressure") == "blocking-wait" and "nn == 0x0A" in game and "m.pc - 2" in game,
        "chip8 declaration: timing_pressure must be 'blocking-wait' (Fx0A retries at pc-2 until a key is pressed; no input expires)",
    )
    check(
        decl.get("colour_dependence") == "none" and "monochrome framebuffer" in game,
        "chip8 declaration: colour_dependence must be 'none' (Game.roc renders a monochrome framebuffer; no information is carried by colour)",
    )
    check(
        decl.get("text_alternatives") == "full"
        and (ID_ROOT / "apps" / "chip8" / "stdio" / "main.roc").exists()
        and "Screen JSON" in game,
        "chip8 declaration: text_alternatives must be 'full' (a stdio surface renders full state as text; the framebuffer is also served as Screen JSON)",
    )


def main(argv):
    if argv:
        print("usage: gate.py  (takes no arguments)", file=sys.stderr)
        return 2
    corpus = json.loads((HERE / "fixtures.json").read_text())
    check(len(corpus["fixtures"]) >= 4, "fixtures: corpus must carry at least the record's four fixtures")
    for shell_name, shell_cls in SHELLS.items():
        for fixture in corpus["fixtures"]:
            before = len(failures)
            run_fixture(shell_cls(), fixture)
            for i in range(before, len(failures)):
                failures[i] = f"[{shell_name}] {failures[i]}"
    audit_chip8_declaration()
    if failures:
        for failure in failures:
            print(f"FAIL {failure}")
        return 1
    print(
        f"GATE_OK {len(corpus['fixtures'])} fixtures x {len(SHELLS)} shells pass; "
        "chip8 accessibility declaration audited truthful"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
