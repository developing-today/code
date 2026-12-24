"""List top-level Roc definitions that app files copy word for word.

Operator script argument contract (#3352): every argument is declared and
validated strictly with ``allow_abbrev=False``; unaccounted arguments exit
with status 2. This reads source files only and changes nothing.

A definition is its signature line, its ``name =`` line and everything up to
the next blank line or comment heading. Two copies count as the same only when
their text is identical, so a rename or a reformat counts as a different
definition. Use it to find the next helper worth moving into a shared package.
"""

import argparse
import collections
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DEFINITION = re.compile(
    r"(?m)^([a-z_][a-z0-9_]*) : [^\n]+\n\1 = [\s\S]*?(?=\n\n|\n## |\n# |\Z)"
)


def census(root, min_bytes):
    copies = collections.defaultdict(list)
    for path in sorted((root / "apps").glob("*/*/*.roc")):
        text = path.read_text(encoding="utf-8", errors="replace")
        for match in DEFINITION.finditer(text):
            body = match.group(0)
            if len(body.encode()) >= min_bytes:
                copies[body].append(str(path.relative_to(root)))
    rows = [
        {
            "name": DEFINITION.match(body).group(1),
            "copies": len(files),
            "lines": body.count("\n") + 1,
            "files": files,
        }
        for body, files in copies.items()
        if len(files) > 1
    ]
    rows.sort(key=lambda row: (-row["copies"], row["name"]))
    return rows


def main(argv):
    parser = argparse.ArgumentParser(
        description=__doc__.splitlines()[0], allow_abbrev=False
    )
    parser.add_argument(
        "--top", type=int, default=20, help="rows to print (default 20)"
    )
    parser.add_argument(
        "--min-bytes",
        type=int,
        default=80,
        help="skip definitions shorter than this (default 80)",
    )
    parser.add_argument(
        "--json", action="store_true", help="print JSON rows with every file"
    )
    args = parser.parse_args(argv)
    if args.top < 1 or args.min_bytes < 1:
        parser.error("--top and --min-bytes must be positive")
    rows = census(ROOT, args.min_bytes)[: args.top]
    if args.json:
        print(json.dumps(rows, indent=2))
    else:
        print("| Definition | Copies | Lines |\n| --- | --- | --- |")
        for row in rows:
            print(f"| `{row['name']}` | {row['copies']} | {row['lines']} |")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
