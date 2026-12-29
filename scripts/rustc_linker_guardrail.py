#!/usr/bin/env python3
"""Release-profile linker guardrails (#27431).

Grounded in the linker-flavor / link-dead-code research supplement
(batch 21513-b313, cells I412-I414):

* ``-C link-dead-code`` in a release profile keeps dead code in the
  shipped binary (size, and dead code stays reachable to audit tools).
  It is legitimate for coverage / test builds, so the audit flags it
  only in release context: a ``[profile.release]``-style section, a
  line naming release, or a release workflow/config file. A deliberate
  exception carries ``linker-guardrail: allow <reason>``.
* A custom wrapper passed via ``-C linker=<path>`` (a script, or any
  path whose basename is not a known linker driver) requires an
  explicit ``-C linker-flavor=<flavor>`` in the same config file:
  rustc otherwise guesses the flavor from the wrapper name and passes
  driver-specific arguments the wrapper may not understand.

Research notes under doc/ are skipped.
"""

import re
import sys
from pathlib import Path

SUFFIXES = {".toml", ".nix", ".yml", ".yaml", ".sh", ".json", ".mk"}
SKIP_DIRS = {".git", "doc", "target", "node_modules"}
SELF = {"rustc_linker_guardrail.py", "test_rustc_linker_guardrail.py"}
KNOWN_DRIVERS = {
    "cc",
    "gcc",
    "clang",
    "ld",
    "ld.lld",
    "lld",
    "mold",
    "link.exe",
    "lld-link",
    "wasm-ld",
    "rust-lld",
    "g++",
    "clang++",
    "c++",
}
LINK_DEAD = re.compile(r"link-dead-code\s*(?:=\s*(y|yes|true|on|1)\b)?")
LINKER = re.compile(r"linker\s*=\s*\"?([^\s\"',\]]+)")
FLAVOR = re.compile(r"linker-flavor\s*=")
RELEASE_SECTION = re.compile(r"\[\s*profile\.release")
RELEASE_WORD = re.compile(r"\brelease\b", re.IGNORECASE)


def is_wrapper(linker_value):
    base = linker_value.rstrip("/").rsplit("/", 1)[-1].lower()
    if base in KNOWN_DRIVERS:
        return False
    if base.endswith((".sh", ".py", ".pl", ".rb")):
        return True
    # A path to something that is not a known driver is a wrapper until
    # proven otherwise; a bare unknown name is left alone (PATH lookup
    # of a real driver we do not know).
    return "/" in linker_value


def check_config_text(text, path="<config>"):
    findings = []
    lines = text.splitlines()
    has_flavor = any(FLAVOR.search(line) for line in lines)
    in_release_section = False
    for lineno, line in enumerate(lines, 1):
        stripped = line.strip()
        if stripped.startswith("["):
            in_release_section = bool(RELEASE_SECTION.search(stripped))
        if "linker-guardrail: allow" in line:
            continue
        if LINK_DEAD.search(line) and (in_release_section or RELEASE_WORD.search(line)):
            findings.append(
                f"{path}:{lineno}: link-dead-code in release profile: {stripped}"
            )
        match = LINKER.search(line)
        if match and not FLAVOR.search(line):
            value = match.group(1)
            # `linker-flavor=` also matches LINKER's prefix guard below.
            if not line[match.start() :].startswith("linker-flavor"):
                if is_wrapper(value) and not has_flavor:
                    findings.append(
                        f"{path}:{lineno}: custom linker wrapper {value!r} "
                        "without explicit -C linker-flavor"
                    )
    return findings


def audit(root):
    findings = []
    for path in sorted(Path(root).rglob("*")):
        if not path.is_file() or path.suffix not in SUFFIXES:
            continue
        rel = path.relative_to(root)
        if path.name in SELF or SKIP_DIRS & set(rel.parts):
            continue
        try:
            text = path.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError):
            continue
        findings.extend(check_config_text(text, str(rel)))
    return findings


def main(argv):
    root = Path(argv[1]) if len(argv) > 1 else Path.cwd()
    findings = audit(root)
    for finding in findings:
        print(finding)
    print(f"linker-guardrail: {len(findings)} finding(s) under {root}")
    return 1 if findings else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
