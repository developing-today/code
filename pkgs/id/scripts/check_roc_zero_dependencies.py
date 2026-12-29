"""Check first-party Roc packages explicitly advertised as zero-dependency.

This is a source/header consistency check, not proof of runtime purity or
a replacement for compile tests and the transitive library import gate.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path


CLAIM = re.compile(r"^\s*##\s+(?:pure,\s+)?zero-dependency\b", re.IGNORECASE)
EMPTY_HEADER = re.compile(r"\Apackage\s+\[[^\[\]{}]*\]\s*\{\s*\}(?:[ \t]*(?:\n|\Z))")
DEP_HEADER = re.compile(r"\Apackage\s+\[[^\[\]{}]*\]\s*\{(.*)", re.DOTALL)
ALIAS = re.compile(r"(?:^|,|\n)\s*([A-Za-z_][A-Za-z_0-9]*)\s*:")


def check(packages: Path) -> tuple[int, list[str]]:
    count = 0
    findings = []
    for header in sorted(packages.glob("*/package.roc")):
        if header.is_symlink():
            findings.append(f"{header.parent.name}: package.roc is a symlink")
            continue
        lines = header.read_text(encoding="utf-8").splitlines()
        first = next((n for n, line in enumerate(lines) if line.strip() and not line.lstrip().startswith("#")), len(lines))
        if not any(CLAIM.match(line) for line in lines[:first]):
            continue
        count += 1
        body = "\n".join(line for line in lines[first:] if not line.lstrip().startswith("#")).lstrip()
        if EMPTY_HEADER.match(body):
            continue
        deps = DEP_HEADER.match(body)
        aliases = sorted(set(ALIAS.findall(deps[1]))) if deps else []
        detail = f"declares package aliases: {', '.join(aliases)}" if aliases else "requires a verifiably empty package import table"
        findings.append(f"{header.parent.name}/package.roc: zero-dependency claim {detail}")
    if not count:
        findings.append("no explicitly zero-dependency Roc package headers found")
    return count, findings


def main() -> int:
    count, findings = check(Path(__file__).resolve().parent.parent / "packages")
    for finding in findings:
        print(finding, file=sys.stderr)
    if findings:
        return 1
    print(f"ROC_ZERO_DEPENDENCY_HEADERS_OK {count}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
