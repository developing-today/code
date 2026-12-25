#!/usr/bin/env python3
"""Workspace resolver audit (oracle: Cargo feature resolver v2, #24904).

Every manifest in the live tree that opens a `[workspace]` table is a
workspace root and must declare its feature resolver explicitly --
`resolver = "2"` or `resolver = "3"` inside the `[workspace]` table --
instead of silently inheriting the edition-based default. A virtual
workspace without the declaration defaults to resolver "1", whose
feature unification differs between build and dev-dependency graphs
(the dev-dependency feature leak resolver v2 exists to prevent).

Scope: the live tree. Excluded, deliberately:
- `doc/**` -- dated research records and spikes; frozen, not built.
- `pkgs/id/preservation/fixtures/**` -- frozen recovery fixtures whose
  bytes are the fixture; editing them would falsify the fixture.
- Member crates (manifests with no `[workspace]` table) inherit the
  resolver of their workspace root; there is nothing to declare.

Usage: python3 scripts/workspace-resolver-audit.py [repo-root]
Exit code 0 when every workspace root declares resolver "2"/"3",
1 with one line per violation otherwise.
"""

import re
import sys
from pathlib import Path

EXCLUDED_PREFIXES = ("doc/", "pkgs/id/preservation/fixtures/")
WORKSPACE_RE = re.compile(r"^\[workspace\]\s*$", re.M)
RESOLVER_RE = re.compile(r"^resolver\s*=\s*\"([23])\"\s*$", re.M)
TABLE_RE = re.compile(r"^\[", re.M)


def workspace_table(text: str) -> str | None:
    """Return the body of the `[workspace]` table, or None."""
    m = WORKSPACE_RE.search(text)
    if m is None:
        return None
    rest = text[m.end() :]
    nxt = TABLE_RE.search(rest)
    return rest[: nxt.start()] if nxt else rest


def main() -> int:
    root = Path(sys.argv[1] if len(sys.argv) > 1 else ".")
    violations: list[str] = []
    checked = 0
    for manifest in sorted(root.rglob("Cargo.toml")):
        rel = manifest.relative_to(root).as_posix()
        if rel.startswith(EXCLUDED_PREFIXES):
            continue
        table = workspace_table(manifest.read_text())
        if table is None:
            continue
        checked += 1
        if RESOLVER_RE.search(table) is None:
            violations.append(rel)
    for rel in violations:
        print(f"missing explicit resolver: {rel}")
    print(f"workspace roots checked: {checked}, violations: {len(violations)}")
    return 1 if violations else 0


if __name__ == "__main__":
    sys.exit(main())
