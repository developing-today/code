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
    args = parser.parse_args(argv)
    names = set()
    for name, artifact in args.item:
        if not re.fullmatch(r"[a-z0-9][a-z0-9-]{0,79}/(?:web|program)", name):
            parser.error("each item needs an app slug and /web or /program")
        if not artifact or not artifact.strip() or "\x00" in artifact:
            parser.error("each item artifact path must not be empty")
        if name in names:
            parser.error(f"duplicate item: {name}")
        names.add(name)

    rows = []
    for name, artifact in sorted(args.item):
        try:
            size = inspect_size(Path(artifact))
        except (OSError, ValueError):
            rows.append({"app": name, "bytes": None, "status": "unmeasurable"})
            continue
        status = "within" if size < EXCLUSIVE_DEFAULT else "over"
        rows.append({"app": name, "bytes": size, "status": status})

    print(json.dumps({"schema": 1, "exclusive_limit_bytes": EXCLUSIVE_DEFAULT,
                      "items": rows}, indent=2))
    statuses = {row["status"] for row in rows}
    return 2 if "unmeasurable" in statuses else int("over" in statuses)


if __name__ == "__main__":
    raise SystemExit(main())
