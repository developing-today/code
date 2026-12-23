"""Report a batch of explicitly supplied final Roc Wasm artifacts as JSON.

Operator script argument contract (#3352): every argument is declared and
validated strictly with ``allow_abbrev=False`` before inspecting any files;
unaccounted or malformed inputs exit with status 2.
"""

import argparse
import json
from pathlib import Path
import re
import sys

SCRIPT_DIR = str(Path(__file__).resolve().parent)
if SCRIPT_DIR not in sys.path:
    sys.path.insert(0, SCRIPT_DIR)

from roc_wasm_budget import EXCLUSIVE_DEFAULT, inspect_size


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--item", action="append", required=True, nargs=2,
                        metavar=("APP/SURFACE", "ARTIFACT"))
    parser.add_argument("--exclusive-limit-bytes", type=int, default=EXCLUSIVE_DEFAULT,
                        help="exclusive upper bound in bytes (must be > 0)")
    parser.add_argument("--summary", action="store_true",
                        help="include aggregate status counts and measured total bytes")
    args = parser.parse_args(argv)
    if args.exclusive_limit_bytes <= 0:
        parser.error("--exclusive-limit-bytes must be a positive integer")
    names = set()
    for name, artifact in args.item:
        if not re.fullmatch(r"[a-z0-9][a-z0-9-]{0,79}/(?:web|program)", name):
            parser.error("each item needs an app slug and /web or /program")
        if not artifact or not artifact.strip() or "\x00" in artifact:
            parser.error("each item artifact path must not be empty")
        if name in names:
            parser.error(f"duplicate item: {name}")
        names.add(name)

    limit = args.exclusive_limit_bytes
    rows = []
    for name, artifact in sorted(args.item):
        try:
            size = inspect_size(Path(artifact))
        except (OSError, ValueError):
            rows.append({"app": name, "bytes": None, "status": "unmeasurable"})
            continue
        status = "within" if size < limit else "over"
        rows.append({"app": name, "bytes": size, "status": status})

    payload = {"schema": 1, "exclusive_limit_bytes": limit, "items": rows}
    if args.summary:
        payload["summary"] = {
            "total": len(rows),
            "within": sum(1 for row in rows if row["status"] == "within"),
            "over": sum(1 for row in rows if row["status"] == "over"),
            "unmeasurable": sum(1 for row in rows if row["status"] == "unmeasurable"),
            "total_bytes": sum(row["bytes"] for row in rows if row["bytes"] is not None),
        }
    print(json.dumps(payload, indent=2))
    statuses = {row["status"] for row in rows}
    return 2 if "unmeasurable" in statuses else int("over" in statuses)


if __name__ == "__main__":
    raise SystemExit(main())
