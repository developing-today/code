#!/usr/bin/env python3
"""Audit apps for private RocJson helper copies (#29561).

Apps should read saves/records through RocJson's fallback readers
(`get_string_or`, `get_bool_or`, `get_array_or`, `get_u64_or`,
`as_string_or`, `encode_or`) instead of carrying hand-written
copies. This inventories definitions of the known copied helper
names against RocJson usage, so migration progress is visible in
CI. Scans .roc files under the given root (default pkgs/id/apps),
skipping target/ and .git/. Exit 0 always: this is an audit, not
a gate -- some copies differ in accepted input (19-digit or
unbounded number readers, `string_value` passed by name to
List.map) and are tracked on #29561.
"""
import os
import re
import sys
from pathlib import Path

HELPERS = [
    "encode_json_safe",
    "json_u64_or",
    "json_bool_or",
    "json_str_or",
    "json_array",
    "json_as_str_or",
    "parse_u64_or",
    "string_value",
]
PRIVATE = {
    name: re.compile(rf"^\s*{name}\s*[:=]", re.MULTILINE) for name in HELPERS
}
SHARED = re.compile(r"\bRocJson\.")
SKIP_DIRS = {".git", "target", "node_modules"}


def scan_text(text):
    """Return list of (category, lineno, line) private-copy hits."""
    hits = []
    lines = text.splitlines()
    for name, pattern in PRIVATE.items():
        for match in pattern.finditer(text):
            lineno = text.count("\n", 0, match.start()) + 1
            hits.append((f"helper_{name}", lineno, lines[lineno - 1].strip()))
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
    counts = {f"helper_{name}": 0 for name in HELPERS}
    for name, path, lineno, line in results:
        counts[name] += 1
        print(f"{name} {path}:{lineno}: {line}")
    for name in sorted(counts):
        print(f"count {name}={counts[name]}")
    print(f"count shared_rocjson_use={shared}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
