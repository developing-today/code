#!/usr/bin/env python3
"""Audit Midway games for hand-written tape headers (#29534).

Games should save/restore through id-midway-kit's `Tape.write` /
`Tape.replay` (and build records with `Record.completion`) instead
of writing the `<tag><seed+10><difficulty><keys>` header by hand.
A standard two-digit marker is recognised by the `seed + 10` two-digit
seed encoding in app code. This inventories the remaining hand
markers against shared-kit usage so migration progress is visible
in CI. Scans .roc files under the given root (default
pkgs/id/apps), skipping target/ and .git/. Exit 0 always: this is
an audit, not a gate -- the remaining games use save formats Tape
cannot express without changing saved text, tracked on #29534. The
separate documented custom-layout count is a source-file presence
check, not an inference from the two-digit marker or a codec validator.
"""

import os
import re
import sys
from pathlib import Path

HAND_HEADER = re.compile(r"\bseed\s*\+\s*10\b")
SHARED = {
    "tape_write": re.compile(r"\bTape\.write(?:_seed)?\b"),
    "tape_replay": re.compile(r"\bTape\.replay(?:_seed)?\b"),
    "record_completion": re.compile(r"\bRecord\.completion\b"),
}
SKIP_DIRS = {".git", "target", "node_modules"}

# Format inventory recorded in #29534 after #29920. Deliberately not a
# heuristic based on seed arithmetic: custom layouts may save differently.
DOCUMENTED_CUSTOM = {
    "seed11_seat_level_cursor": (
        "brass-darts",
        "coral-casino",
        "harbor-auction",
        "poker-dice",
        "summit-bluff",
        "vault-dice",
    ),
    "seed11_pick_log": ("gilded-draw", "moon-wheel", "twin-banco", "velvet-twenty-one"),
    "seed4": ("pig-picnic", "shutter-nine", "summit-dice"),
    "replay_cursor": ("twelve-bridges",),
    "custom": ("euchre-table", "fleet-five"),
}


def documented_layouts(root):
    root = Path(root)
    return [
        (app, shape, (root / app / "game" / "Game.roc").is_file())
        for shape, apps in DOCUMENTED_CUSTOM.items()
        for app in apps
    ]


def scan_text(text):
    """Return list of (category, lineno, line) hand-header hits."""
    hits = []
    lines = text.splitlines()
    for match in HAND_HEADER.finditer(text):
        lineno = text.count("\n", 0, match.start()) + 1
        hits.append(("hand_header", lineno, lines[lineno - 1].strip()))
    return hits


def scan_tree(root):
    root = Path(root)
    results = []
    shared = {name: 0 for name in SHARED}
    paths = []
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames[:] = [d for d in dirnames if d not in SKIP_DIRS]
        paths.extend(Path(dirpath) / f for f in filenames if f.endswith(".roc"))
    for path in sorted(paths):
        try:
            text = path.read_text(errors="replace")
        except OSError:
            continue
        for name, pattern in SHARED.items():
            if pattern.search(text):
                shared[name] += 1
        for name, lineno, line in scan_text(text):
            results.append((name, str(path.relative_to(root)), lineno, line))
    return results, shared


def main(argv):
    root = argv[1] if len(argv) > 1 else "pkgs/id/apps"
    results, shared = scan_tree(root)
    for name, path, lineno, line in results:
        print(f"{name} {path}:{lineno}: {line}")
    print(f"count hand_header={len(results)}")
    layouts = documented_layouts(root)
    for app, shape, present in layouts:
        print(
            f"documented_layout {app} {shape} source={'present' if present else 'missing'}"
        )
    print(
        f"count documented_custom_source_present={sum(present for _, _, present in layouts)}"
    )
    print(
        f"count documented_custom_source_missing={sum(not present for _, _, present in layouts)}"
    )
    for name in sorted(shared):
        print(f"count shared_{name}={shared[name]}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
