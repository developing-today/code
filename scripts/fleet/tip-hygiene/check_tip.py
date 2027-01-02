#!/usr/bin/env python3
"""Tip-hygiene census for one repo (code#3205).

The standing task in code#3205 re-runs a per-repo hygiene census every
quarter (or sooner when a trigger fires): tracked-blob count and total
bytes at the tip, the largest blobs, and any junk classes at the tip.
The 2026-10-31 census and its follow-up passes were manual `git
ls-tree` readings recorded in issue comments; this harness makes one
pass one command, with the classification stated once, here, instead
of re-derived per pass.

Junk classes (from code#3205: "build outputs, binaries, logs,
scratch/dump dirs, committed databases"). Every tracked blob lands in
exactly one class; first match wins, in this order:

- scratch:      any path component is exactly `scratch`, `dump`,
                `dumps` or `tmp`
- build-output: any path component is exactly `target`, or the
                extension is one of .a .class .o .obj .pyc .rlib
- database:     extension .db .sqlite .sqlite3
- log:          extension .log
- binary:       extension .bin .dll .dylib .exe .rh .so
- content:      everything else

A directory named `build` is deliberately NOT a junk signal: source
trees use it for modules (pkgs/roc/build in this repo is Roc source).
Build outputs are caught by the `target` component and by extension.

The census is observe-only: it prints one JSON document and writes
nothing. A junk finding is data for the quarterly pass, not a failure
of this tool; exit 0 means the census ran.

Argument contract (#3352): the whole command line is declared below
and parsed strictly before any subprocess or file read. Unknown flags,
stray positionals and valueless options are usage errors (exit 2);
exactly one of --fixture / --repo-dir must be given. `--opt=value`
works identically to `--opt value` (argparse semantics).

Usage:
    check_tip.py --repo-dir DIR [--ref REF] [--top N]
                 [--large-blob-mib MIB]
    check_tip.py --fixture JSON [--top N] [--large-blob-mib MIB]

`--fixture` replaces the git read with a JSON file shaped
{"entries": [{"path": ..., "size": ...}, ...]}, so the whole census
runs offline in tests. Live mode runs
`git -C DIR ls-tree -r -l REF` and counts blob entries only.
"""

from __future__ import annotations

import argparse
import json
import math
import os
import subprocess
import sys

SCRATCH_COMPONENTS = {"scratch", "dump", "dumps", "tmp"}
BUILD_OUTPUT_COMPONENTS = {"target"}
BUILD_OUTPUT_EXTENSIONS = {".a", ".class", ".o", ".obj", ".pyc", ".rlib"}
DATABASE_EXTENSIONS = {".db", ".sqlite", ".sqlite3"}
LOG_EXTENSIONS = {".log"}
BINARY_EXTENSIONS = {".bin", ".dll", ".dylib", ".exe", ".rh", ".so"}

CLASS_ORDER = ["content", "build-output", "binary", "log", "database", "scratch"]
DEFAULT_TOP = 20
DEFAULT_LARGE_BLOB_MIB = 10.0


def classify(path: str) -> str:
    parts = path.split("/")
    components = parts[:-1]
    name = parts[-1]
    ext = "." + name.rsplit(".", 1)[1].lower() if "." in name else ""
    if any(c in SCRATCH_COMPONENTS for c in components):
        return "scratch"
    if (
        any(c in BUILD_OUTPUT_COMPONENTS for c in components)
        or ext in BUILD_OUTPUT_EXTENSIONS
    ):
        return "build-output"
    if ext in DATABASE_EXTENSIONS:
        return "database"
    if ext in LOG_EXTENSIONS:
        return "log"
    if ext in BINARY_EXTENSIONS:
        return "binary"
    return "content"


def census(
    entries: list[dict],
    top: int = DEFAULT_TOP,
    large_blob_mib: float = DEFAULT_LARGE_BLOB_MIB,
) -> dict:
    if isinstance(top, bool) or not isinstance(top, int) or top < 0:
        raise ValueError("--top must be a non-negative integer")
    if (
        isinstance(large_blob_mib, bool)
        or not isinstance(large_blob_mib, (int, float))
        or not math.isfinite(large_blob_mib)
        or large_blob_mib < 0
    ):
        raise ValueError("--large-blob-mib must be a finite non-negative number")
    classes = {name: {"count": 0, "bytes": 0} for name in CLASS_ORDER}
    total_bytes = 0
    for entry in entries:
        cls = classify(entry["path"])
        classes[cls]["count"] += 1
        classes[cls]["bytes"] += entry["size"]
        total_bytes += entry["size"]
    junk_count = sum(c["count"] for name, c in classes.items() if name != "content")
    junk_bytes = sum(c["bytes"] for name, c in classes.items() if name != "content")
    threshold = int(large_blob_mib * 1024 * 1024)
    large = sorted(
        (e for e in entries if e["size"] >= threshold),
        key=lambda e: e["size"],
        reverse=True,
    )[:top]
    return {
        "blob_count": len(entries),
        "total_bytes": total_bytes,
        "classes": classes,
        "junk": {"count": junk_count, "bytes": junk_bytes},
        "large_blobs": [{"path": e["path"], "size": e["size"]} for e in large],
    }


def _unquote_git(path: str) -> str:
    """Decode a git C-style quoted path; unquoted paths pass through.

    `git ls-tree` quotes paths with non-ASCII/control characters, and
    the quoted form misclassifies (e.g. a trailing quote defeats the
    extension match), under-counting junk.
    """
    if len(path) < 2 or not (path.startswith('"') and path.endswith('"')):
        return path
    escapes = {
        "a": b"\a",
        "b": b"\b",
        "f": b"\f",
        "n": b"\n",
        "r": b"\r",
        "t": b"\t",
        "v": b"\v",
        "\\": b"\\",
        '"': b'"',
    }
    raw = bytearray()
    body = path[1:-1]
    index = 0
    while index < len(body):
        char = body[index]
        if char != "\\" or index + 1 >= len(body):
            raw.extend(char.encode("utf-8", "surrogateescape"))
            index += 1
        elif body[index + 1] in "01234567":
            end = index + 1
            while end < len(body) and end < index + 4 and body[end] in "01234567":
                end += 1
            raw.append(int(body[index + 1 : end], 8) & 0xFF)
            index = end
        else:
            raw.extend(escapes.get(body[index + 1], body[index + 1].encode()))
            index += 2
    return raw.decode("utf-8", "surrogateescape")


def entries_from_fixture(path: str) -> list[dict]:
    with open(path, encoding="utf-8") as fh:
        doc = json.load(fh)
    if not isinstance(doc, dict) or not isinstance(doc.get("entries"), list):
        raise ValueError('fixture must be {"entries": [{"path": ..., "size": ...}]}')
    entries = []
    for entry in doc["entries"]:
        if (
            not isinstance(entry, dict)
            or not isinstance(entry.get("path"), str)
            or not entry["path"]
            or isinstance(entry.get("size"), bool)
            or not isinstance(entry.get("size"), int)
            or entry["size"] < 0
        ):
            raise ValueError(
                "fixture entries need a non-empty string path and a "
                "non-negative integer size"
            )
        entries.append({"path": entry["path"], "size": entry["size"]})
    return entries


# Caller-set git redirection variables would census some other repo
# than --repo-dir: -C does not override GIT_DIR (#24210, the #24071
# pattern; cf. scripts/id/gate.py _operator_env).
_GIT_REDIRECT_VARS = frozenset(
    {
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_COMMON_DIR",
    }
)


def entries_from_git(repo_dir: str, ref: str) -> list[dict]:
    if not ref or ref.startswith("-"):
        raise ValueError("--ref must be a ref name, not an option")
    env = {k: v for k, v in os.environ.items() if k not in _GIT_REDIRECT_VARS}
    proc = subprocess.run(
        ["git", "-C", repo_dir, "ls-tree", "-r", "-l", ref],
        capture_output=True,
        text=True,
        check=False,
        env=env,
    )
    if proc.returncode != 0:
        detail = proc.stderr.strip().splitlines()
        raise ValueError(
            f"git ls-tree failed for {repo_dir!r} at {ref!r}"
            + (f": {detail[-1]}" if detail else "")
        )
    out = proc.stdout
    entries = []
    for line in out.splitlines():
        meta, _, path = line.partition("\t")
        fields = meta.split()
        if len(fields) < 4 or fields[1] != "blob" or fields[3] == "-":
            continue
        entries.append({"path": _unquote_git(path), "size": int(fields[3])})
    return entries


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Tip-hygiene census for one repo (code#3205).",
        allow_abbrev=False,
    )
    parser.add_argument("--repo-dir", help="git checkout to census (live mode)")
    parser.add_argument(
        "--ref", default="HEAD", help="ref whose tip tree is censused (default HEAD)"
    )
    parser.add_argument(
        "--fixture", help="JSON entry list replacing the git read (offline mode)"
    )
    parser.add_argument(
        "--top",
        type=int,
        default=DEFAULT_TOP,
        help="max large blobs to report (default 20)",
    )
    parser.add_argument(
        "--large-blob-mib",
        type=float,
        default=DEFAULT_LARGE_BLOB_MIB,
        help="large-blob threshold in MiB (default 10)",
    )
    args = parser.parse_args(argv)
    if bool(args.fixture) == bool(args.repo_dir):
        parser.error("exactly one of --fixture / --repo-dir is required")
    if args.top < 0:
        parser.error("--top must be a non-negative integer")
    if not math.isfinite(args.large_blob_mib) or args.large_blob_mib < 0:
        parser.error("--large-blob-mib must be a finite non-negative number")
    try:
        if args.fixture:
            entries = entries_from_fixture(args.fixture)
            source = {"fixture": args.fixture}
        else:
            entries = entries_from_git(args.repo_dir, args.ref)
            source = {"repo_dir": args.repo_dir, "ref": args.ref}
        report = census(entries, top=args.top, large_blob_mib=args.large_blob_mib)
    except (OSError, ValueError) as error:
        print(f"check_tip: {error}", file=sys.stderr)
        return 1
    report["source"] = source
    json.dump(report, sys.stdout, indent=1, sort_keys=True)
    sys.stdout.write("\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
