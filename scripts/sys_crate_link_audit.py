#!/usr/bin/env python3
"""Cargo -sys crate build-script linker directive audit (#26939).

Inventories, across the tree:

- ``*-sys`` dependencies declared in ``Cargo.toml`` files (the crates
  whose build scripts own native linking);
- ``cargo:rustc-link-lib`` / ``cargo:rustc-link-search`` /
  ``cargo:rustc-link-arg`` / ``cargo:rustc-link-flags`` directives
  emitted as string literals from ``build.rs`` files;
- duplicate directives within one ``build.rs`` (the same directive
  emitted twice is at best noise, at worst a stale copy left behind
  when the link configuration changed);
- ``rustc-link-lib`` directives with no ``kind=`` qualifier
  (``static=`` / ``dylib=`` / ``framework=``), where the linker picks
  whichever form it finds first and builds stop being reproducible
  across hosts that have both.

Default run is an inventory (exit 0, counts printed); ``--strict``
exits 1 on duplicate directives. Lexical: directives built by string
formatting with non-literal tails are counted by their literal prefix.
Vendor, fixture and build-output trees are excluded.
"""

import re
import sys
from collections import Counter
from pathlib import Path

EXCLUDED_PARTS = {"vendor", "fixtures", "target", "node_modules"}

SYS_DEP_RE = re.compile(r"^\s*([A-Za-z0-9_-]+-sys)\s*(?:=|\.)", re.MULTILINE)
DIRECTIVE_RE = re.compile(
    r'"cargo:(rustc-link-(?:lib|search|arg|flags))'
    r'(?:=([^"\\]*))?"'
)
LINK_KINDS = ("static=", "dylib=", "framework=", "verbatim=")


def parse_sys_deps(toml_text):
    """Names of *-sys dependencies declared in a Cargo.toml."""
    return sorted(set(SYS_DEP_RE.findall(toml_text)))


def parse_link_directives(rs_text):
    """(directive, value) pairs emitted as literals in a build.rs."""
    return [
        (m.group(1), (m.group(2) or "").strip()) for m in DIRECTIVE_RE.finditer(rs_text)
    ]


def find_duplicates(directives):
    counts = Counter(directives)
    return sorted(d for d, n in counts.items() if n > 1)


def unqualified_link_libs(directives):
    return [
        v
        for kind, v in directives
        if kind == "rustc-link-lib"
        and v
        and not v.startswith(LINK_KINDS)
        and "=" not in v.split(",")[0]
    ]


def audit_tree(root):
    root = Path(root)
    sys_deps = {}
    directives_by_file = {}
    for path in sorted(root.rglob("Cargo.toml")):
        if EXCLUDED_PARTS.intersection(path.parts):
            continue
        try:
            deps = parse_sys_deps(path.read_text(encoding="utf-8", errors="replace"))
        except OSError:
            continue
        if deps:
            sys_deps[str(path)] = deps
    for path in sorted(root.rglob("build.rs")):
        if EXCLUDED_PARTS.intersection(path.parts):
            continue
        try:
            found = parse_link_directives(
                path.read_text(encoding="utf-8", errors="replace")
            )
        except OSError:
            continue
        if found:
            directives_by_file[str(path)] = found
    return sys_deps, directives_by_file


def main(argv):
    strict = "--strict" in argv
    roots = [a for a in argv[1:] if not a.startswith("--")] or ["."]
    sys_deps, by_file = {}, {}
    for root in roots:
        deps, files = audit_tree(root)
        sys_deps.update(deps)
        by_file.update(files)
    all_deps = sorted({d for deps in sys_deps.values() for d in deps})
    total = sum(len(v) for v in by_file.values())
    duplicates = {p: find_duplicates(v) for p, v in by_file.items()}
    duplicates = {p: d for p, d in duplicates.items() if d}
    unqualified = {p: unqualified_link_libs(v) for p, v in by_file.items()}
    unqualified = {p: u for p, u in unqualified.items() if u}
    print("count sys_dependencies=%d" % len(all_deps))
    print("count sys_dependency_manifests=%d" % len(sys_deps))
    print("count build_rs_with_link_directives=%d" % len(by_file))
    print("count link_directives=%d" % total)
    print("count duplicate_link_directive_files=%d" % len(duplicates))
    print("count unqualified_link_lib_files=%d" % len(unqualified))
    for path, dups in sorted(duplicates.items()):
        for kind, value in dups:
            print(
                "duplicate %s: cargo:%s=%s emitted more than once "
                "(#26939)" % (path, kind, value)
            )
    return 1 if strict and duplicates else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
