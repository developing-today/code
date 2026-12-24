#!/usr/bin/env python3
"""Audit card apps for private shuffle copies (#26157).

Card apps should deal through the shared id-cards package
(`Cards.draw_shuffle` / `Cards.draw_order`) instead of carrying a
private `shuffle`/`shuffled` definition. This inventories the
remaining private definitions and how many files use the shared
package, so migration progress is visible in CI without a manual
census. Scans .roc files under the given root (default
pkgs/id/apps), skipping target/ and .git/. Exit 0 always: this is
an audit, not a gate -- the remaining games (Canasta, Hanabi,
Mexican Train, Set, Spider Solitaire) deal differently and are
tracked on #26157.
"""

import os
import re
import sys
from pathlib import Path

PRIVATE = re.compile(r"^\s*(?:shuffle|shuffled)\s*[:=]", re.MULTILINE)
SHARED = re.compile(r"Cards\.draw_(?:shuffle|order)\b|import\s+cards\.Cards\b")
SKIP_DIRS = {".git", "target", "node_modules"}


def scan_text(text):
    """Return list of (category, lineno, line) private-copy hits."""
    hits = []
    lines = text.splitlines()
    for match in PRIVATE.finditer(text):
        lineno = text.count("\n", 0, match.start()) + 1
        hits.append(("private_shuffle", lineno, lines[lineno - 1].strip()))
    return hits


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
    for name, path, lineno, line in results:
        print(f"{name} {path}:{lineno}: {line}")
    print(f"count private_shuffle={len(results)}")
    print(f"count shared_cards_use={shared}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
