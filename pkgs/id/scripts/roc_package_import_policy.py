"""Inventory Roc package imports and enforce documented zero-dependency claims.

Operator script argument contract (#3352): every argument is declared and
validated strictly with ``allow_abbrev=False`` before reading any files or
performing package checks; unaccounted or malformed options exit with status 2.

This is a source guard for the shipped syntax and package roster, not a Roc
parser, an effects analyzer, or a runtime capability grant. The default audit
requires the designated pure SDKs; callers can require additional packages.

Each package also gets a capability tier (#26112): ``zero-dependency`` for
documented pure packages, ``pure`` for undocumented packages with no external
imports, ``platform`` when a dependency reaches a platform root
(``world``/``pf``/``platform`` or a known in-tree platform path), and
``external`` for any other dependency.
The tier is reported, and a caller can pin it per package with
``--require-tier PACKAGE=TIER`` (repeatable): a missing package or a
tier mismatch is a violation, so a package silently gaining a platform
or external dependency fails the audit instead of merely relabelling.
Documented zero-dependency packages still fail on any dependency at all.
"""
import argparse
import json
from pathlib import Path
import re
import sys

# packages/README.md promises that the first six portable kit libraries have
# no external imports. Additional packages opt in through their header prose.
ZERO_DEPENDENCY_KIT = frozenset({
    "id-foundation", "id-interaction", "id-runtime", "id-scene", "id-sync", "id-live",
    "id-rpg-core", "id-economy", "id-social", "id-roguelike", "id-replay-overlay", "id-utility-kit",
})
REQUIRED_ZERO_DEPENDENCY = frozenset({"id-sim-sdk"})
# A kit member may import the kit's own zero-dependency base, id-foundation,
# instead of copying its primitives (#32030). The base itself stays strictly
# zero-dependency, so a kit member's whole closure still has no external import.
KIT_BASE = ("id-foundation", "../id-foundation/package.roc")
KIT_BASE_ALIAS = re.compile(r'\b([a-zA-Z_]\w*)\s*:\s*"\.\./id-foundation/package\.roc"')
ZERO_DEPENDENCY = re.compile(r"\bzero[- ]dependenc(?:y|ies)\b", re.I)
# Keep newlines so tokens hidden in comments/strings cannot become imports
# and diagnostics can point to the exact offending line.
NON_CODE = re.compile(r'"""[\s\S]*?"""|"(?:\\.|[^"\\\n])*"|#[^\n]*')
HEADER = re.compile(r"(?m)^\s*package\s+\[([^\]]*)\]\s*\{([^}]*)\}")
IMPORT = re.compile(r'(?m)^[ \t]*import[ \t]+([A-Za-z_]\w*(?:\.[A-Za-z_]\w*)*|"")')
ALIAS = re.compile(r"\b([a-zA-Z_]\w*)\s*:")
NON_SOURCE = frozenset({"test", "tests", "dist", "target", "build"})
PLATFORM_ROOTS = frozenset({"world", "pf", "platform"})
PLATFORM_PATHS = frozenset({
    "../../examples/roc-world/package.roc",
    "../../examples/roc-world/platform.roc",
    "../../examples/roc-web-wasm/package.roc",
    "../../examples/roc-web-wasm/platform.roc",
    "../../examples/roc-stdio/package.roc",
    "../../examples/roc-stdio/platform.roc",
})
PLATFORM_ALIAS_MARKER = " (known platform path)"
LITERAL_PATH = re.compile(r'\s*"([^"\n]*)"')
TIERS = ("zero-dependency", "pure", "platform", "external")
DEPENDENCY_ROOT = re.compile(r"(?:package alias |import )([A-Za-z_]\w*)")


def mask(source):
    def replacement(match):
        token = match.group()
        blank = "".join("\n" if c == "\n" else " " for c in token)
        return blank if token.startswith("#") or "\n" in token else '""' + blank[2:]
    return NON_CODE.sub(replacement, source)


def inspect_packages(root):
    """Return one inventory row per package and oracle-ready diagnostics."""
    rows, violations = [], []
    for folder in sorted(root.iterdir()):
        if not folder.is_dir() or not folder.name.startswith("id-"):
            continue
        manifest = next((folder / name for name in ("package.roc", "main.roc")
                         if (folder / name).is_file()), None)
        if manifest is None:
            violations.append(f"{folder.name}: no package.roc or main.roc manifest")
            continue
        try:
            source = manifest.read_text(encoding="utf-8")
        except UnicodeDecodeError:
            violations.append(f"{folder.name}/{manifest.name}: invalid UTF-8")
            continue
        code = mask(source)
        header = HEADER.search(code)
        if header is None:
            violations.append(f"{folder.name}/{manifest.name}: unsupported Roc package header")
            continue
        leading = source[:header.start(1)].splitlines()
        # A module the manifest exposes is the package's own, even when it
        # is generated and absent from a checkout (id-sprites' Gallery).
        exposed = set(re.findall(r"[A-Z]\w*", header.group(1)))
        documented = folder.name in ZERO_DEPENDENCY_KIT or any(
            line.lstrip().startswith("#") and ZERO_DEPENDENCY.search(line) for line in leading
        )
        label = "zero-dependency" if documented else "unclassified"
        dependencies = []
        alias_matches = list(ALIAS.finditer(header.group(2)))
        aliases = [match.group(1) for match in alias_matches]
        # The masked header locates real declarations; read only the
        # corresponding literal path from the original source. Alias names
        # are presentation choices, not evidence of the actual dependency.
        platform_aliases = set()
        raw_header = source[header.start(2):header.end(2)]
        for match in alias_matches:
            literal = LITERAL_PATH.match(raw_header, match.end())
            if literal and literal.group(1) in PLATFORM_PATHS:
                platform_aliases.add(match.group(1))
        if header.group(2).strip() and not aliases:
            aliases = ["<unparsed package dependency>"]
        kit_base = set()
        if folder.name in ZERO_DEPENDENCY_KIT and folder.name != KIT_BASE[0]:
            kit_base = set(KIT_BASE_ALIAS.findall(source[header.start(2):header.end(2)]))
        for alias in aliases:
            if alias not in kit_base:
                marker = PLATFORM_ALIAS_MARKER if alias in platform_aliases and alias not in PLATFORM_ROOTS else ""
                dependencies.append(f"{manifest.name}: package alias {alias}{marker}")
        for path in sorted(folder.rglob("*.roc")):
            rel = path.relative_to(folder)
            if any(part.startswith(".") or part in NON_SOURCE for part in rel.parts[:-1]):
                continue
            try:
                code = mask(path.read_text(encoding="utf-8"))
            except UnicodeDecodeError:
                violations.append(f"{folder.name}/{rel.as_posix()}: invalid UTF-8")
                continue
            for match in IMPORT.finditer(code):
                name = match.group(1)
                if name.split(".")[0] in kit_base:
                    continue
                if re.fullmatch(r"[A-Z]\w*", name) and (
                    name in exposed
                    or (path.parent / (name + ".roc")).is_file()
                    or (folder / (name + ".roc")).is_file()
                ):
                    continue
                line = code.count("\n", 0, match.start()) + 1
                dependencies.append(f"{rel.as_posix()}:{line}: import {name}")
        rows.append((folder.name, label, dependencies))
        if documented:
            violations.extend(f"{folder.name} [zero-dependency]: {item}"
                              for item in dependencies)
    if not rows:
        violations.append("no Roc packages were inspected")
    if missing := ZERO_DEPENDENCY_KIT.difference(name for name, _, _ in rows):
        violations.append("missing documented portable packages: " + ", ".join(sorted(missing)))
    return rows, violations


def parse_args(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--json", action="store_true", help="emit a single structured report")
    parser.add_argument("--require-zero-dependency", action="append", default=[],
                        metavar="PACKAGE", help="require a clean documented package; repeat as needed")
    parser.add_argument("--require-tier", action="append", default=[],
                        metavar="PACKAGE=TIER",
                        help="pin a package to a capability tier "
                             f"({'/'.join(TIERS)}); repeat as needed")
    args = parser.parse_args(argv)
    for name in args.require_zero_dependency:
        if re.fullmatch(r"id-[a-z0-9]+(?:-[a-z0-9]+)*", name) is None:
            parser.error("--require-zero-dependency expects a lower-kebab-case id-* package name")
    pins = {}
    for raw in args.require_tier:
        name, sep, tier = raw.partition("=")
        if not sep or re.fullmatch(r"id-[a-z0-9]+(?:-[a-z0-9]+)*", name) is None \
                or tier not in TIERS:
            parser.error("--require-tier expects PACKAGE=TIER with a "
                         "lower-kebab-case id-* package and a known tier")
        if name in pins and pins[name] != tier:
            parser.error(f"--require-tier pins {name} to conflicting tiers")
        pins[name] = tier
    args.require_tier = sorted(pins.items())
    return args


def package_tier(label, dependencies):
    """Classify one package into a capability tier from its inventory row."""
    if label == "zero-dependency":
        return "zero-dependency"
    if not dependencies:
        return "pure"
    roots = {match.group(1) for item in dependencies
             for match in [DEPENDENCY_ROOT.search(item)] if match}
    if roots & PLATFORM_ROOTS or any(item.endswith(PLATFORM_ALIAS_MARKER) for item in dependencies):
        return "platform"
    return "external"


def required_package_findings(rows, additional=()):
    """List missing or unclassified required packages in deterministic order."""
    by_name = {name: label for name, label, _ in rows}
    findings = []
    for name in dict.fromkeys([*sorted(REQUIRED_ZERO_DEPENDENCY), *additional]):
        if name not in by_name:
            findings.append(f"{name}: required zero-dependency package is missing")
        elif by_name[name] != "zero-dependency":
            findings.append(f"{name}: expected zero-dependency classification, found {by_name[name]}")
    return findings


def required_tier_findings(rows, pins=()):
    """List pinned packages that are missing or in the wrong tier."""
    by_name = {name: (label, dependencies) for name, label, dependencies in rows}
    findings = []
    for name, tier in pins:
        if name not in by_name:
            findings.append(f"{name}: required tier package is missing (pinned {tier})")
        else:
            actual = package_tier(*by_name[name])
            if actual != tier:
                findings.append(f"{name}: expected tier {tier}, found {actual}")
    return findings


def main(argv=None):
    args = parse_args(argv)
    root = Path(__file__).resolve().parents[1] / "packages"
    rows, scan_findings = inspect_packages(root)
    violations = [*scan_findings,
                  *required_package_findings(rows, args.require_zero_dependency),
                  *required_tier_findings(rows, args.require_tier)]
    if args.json:
        report = {
            "format": "id.roc-package-import-policy.v1",
            "package_count": len(rows),
            "packages": [
                {"name": name, "classification": label,
                 "tier": package_tier(label, dependencies),
                 "dependencies": dependencies}
                for name, label, dependencies in rows
            ],
            "violations": violations,
        }
        print(json.dumps(report))
        return int(bool(violations))
    for name, label, dependencies in rows:
        print(f"{name} [{label}/{package_tier(label, dependencies)}]: "
              f"{', '.join(dependencies) or 'no external imports found'}")
    print(f"Inspected {len(rows)} Roc packages")
    for violation in violations:
        print(violation, file=sys.stderr)
    return int(bool(violations))


if __name__ == "__main__":
    sys.exit(main())
