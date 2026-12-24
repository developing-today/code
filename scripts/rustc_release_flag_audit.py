#!/usr/bin/env python3
"""Guard portable release builds against host-specific rustc flags (#27647).

Adopted from the Wave-18 triage of the b306-b341 rustc supplements: flags
that bake the build host into the artifact (target-cpu=native), bloat or
destabilise releases (embed-bitcode, prefer-dynamic), or leak build-tree
paths / slow CI (save-temps) must not appear in build-affecting config.
Research notes under doc/ may discuss them freely and are skipped, as are
this script and its tests. A deliberate exception carries an inline
``rustc-flag-audit: allow <reason>`` marker on the same line.
"""

import re
import sys
from pathlib import Path

PATTERNS = [
    ("target-cpu=native", re.compile(r"target-cpu\s*=\s*native")),
    ("embed-bitcode", re.compile(r"embed-bitcode\s*=\s*(?:yes|true|y)\b")),
    ("prefer-dynamic", re.compile(r"prefer-dynamic\b")),
    ("save-temps", re.compile(r"save-temps\b")),
]
SUFFIXES = {".toml", ".nix", ".yml", ".yaml", ".sh", ".json", ".mk"}
SKIP_DIRS = {".git", "doc", "target", "node_modules"}
SELF = {"rustc_release_flag_audit.py", "test_rustc_release_flag_audit.py"}


def audit(root: Path) -> list[str]:
    findings = []
    for path in sorted(root.rglob("*")):
        if not path.is_file() or path.suffix not in SUFFIXES:
            continue
        if path.name in SELF or SKIP_DIRS & set(path.relative_to(root).parts):
            continue
        try:
            lines = path.read_text(encoding="utf-8", errors="strict").splitlines()
        except (OSError, UnicodeDecodeError):
            continue
        for lineno, line in enumerate(lines, 1):
            if "rustc-flag-audit: allow" in line:
                continue
            for name, pattern in PATTERNS:
                if pattern.search(line):
                    findings.append(
                        f"{path.relative_to(root)}:{lineno}: {name}: {line.strip()}"
                    )
    return findings


def main(argv: list[str]) -> int:
    root = Path(argv[1]) if len(argv) > 1 else Path.cwd()
    findings = audit(root)
    for finding in findings:
        print(finding)
    print(f"rustc-flag-audit: {len(findings)} finding(s) under {root}")
    return 1 if findings else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
