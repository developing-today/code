#!/usr/bin/env python3
"""Audit utility apps for private Workspace command handlers (#29671).

Utility calculator apps should route export/history/undo/redo/
preset commands through the shared id-utility-kit command modules
(WorkspaceCommands, WorkspaceLine, WorkspaceModes, WorkspaceView)
instead of re-implementing `handle_export` and friends per app.
This inventories the remaining private handler definitions
against shared-module usage, so migration progress is visible in
CI. Scans .roc files under the given root (default pkgs/id/apps),
skipping target/ and .git/. Exit 0 always: this is an audit, not
a gate -- the remaining families differ in model shape and
wording and are tracked on #29671.
"""
import os
import re
import sys
from pathlib import Path

HANDLERS = [
    "handle_export",
    "handle_history",
    "handle_undo",
    "handle_redo",
    "handle_presets",
    "is_empty_ws",
]
PRIVATE = {
    name: re.compile(rf"^\s*{name}\s*[:=]", re.MULTILINE) for name in HANDLERS
}
SHARED = re.compile(
    r"\b(?:WorkspaceCommands|WorkspaceLine|WorkspaceModes|WorkspaceView)\."
)
SKIP_DIRS = {".git", "target", "node_modules"}


def scan_text(text):
    """Return list of (category, lineno, line) private-copy hits."""
    hits = []
    lines = text.splitlines()
    for name, pattern in PRIVATE.items():
        for match in pattern.finditer(text):
            lineno = text.count("\n", 0, match.start()) + 1
            hits.append((f"handler_{name}", lineno, lines[lineno - 1].strip()))
    return sorted(hits, key=lambda hit: hit[1])


def scan_tree(root):
    root = Path(root)
    results = []
    shared = 0
    paths = []
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames[:] = [d for d in dirnames if d not in SKIP_DIRS]
        paths.extend(Path(dirpath) / f for f in filenames if f.endswith(".roc"))
    for path in sorted(paths):
        try:
            text = path.read_text(errors="replace")
        except OSError:
            continue
        if SHARED.search(text):
            shared += 1
        for name, lineno, line in scan_text(text):
            results.append((name, str(path.relative_to(root)), lineno, line))
    return results, shared


def main(argv):
    root = argv[1] if len(argv) > 1 else "pkgs/id/apps"
    results, shared = scan_tree(root)
    counts = {f"handler_{name}": 0 for name in HANDLERS}
    for name, path, lineno, line in results:
        counts[name] += 1
        print(f"{name} {path}:{lineno}: {line}")
    for name in sorted(counts):
        print(f"count {name}={counts[name]}")
    print(f"count shared_workspace_use={shared}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
