#!/usr/bin/env python3
"""Check platform taxonomy drift across id-caps, id-render, Launchpad, and packaging parity.

CLI contract (#3352):
  --repo-root <path>  Repository root (default: auto-detected from script location)
  --json              Emit JSON report instead of human-readable summary
  -h, --help          Show this help and exit 0
Any unknown flag, stray positional, or missing option value exits 2.
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path


def parse_args(argv: list[str]) -> tuple[Path, bool]:
    default_root = Path(__file__).resolve().parents[3]
    repo_root = default_root
    as_json = False
    i = 0
    while i < len(argv):
        arg = argv[i]
        if arg in ("-h", "--help"):
            print(__doc__.strip())
            raise SystemExit(0)
        if arg == "--json":
            as_json = True
        elif arg == "--repo-root":
            if i + 1 >= len(argv):
                print("usage error: --repo-root requires a value", file=sys.stderr)
                raise SystemExit(2)
            repo_root = Path(argv[i + 1])
            i += 1
        elif arg.startswith("--repo-root="):
            value = arg.split("=", 1)[1]
            if not value:
                print("usage error: --repo-root requires a non-empty value", file=sys.stderr)
                raise SystemExit(2)
            repo_root = Path(value)
        else:
            print(f"usage error: unexpected argument: {arg}", file=sys.stderr)
            raise SystemExit(2)
        i += 1
    return repo_root, as_json


def extract_enum_variants(path: Path, enum_name: str) -> list[str]:
    text = path.read_text(encoding="utf-8")
    match = re.search(rf"pub enum {enum_name}\s*\{{(.*?)\n\}}", text, re.S)
    if not match:
        raise ValueError(f"Could not find pub enum {enum_name} in {path}")
    body = match.group(1)
    variants: list[str] = []
    for line in body.splitlines():
        stripped = line.strip()
        if not stripped or stripped.startswith("//") or stripped.startswith("#"):
            continue
        m = re.match(r"([A-Z][A-Za-z0-9_]*)\s*,", stripped)
        if m:
            variants.append(m.group(1))
    return variants


def extract_builtin_surface_aliases(path: Path) -> dict[str, str]:
    text = path.read_text(encoding="utf-8")
    match = re.search(
        r"pub const fn app_manifest_alias\(self\).*?match self \{(.*?)\n\s*\}",
        text,
        re.S,
    )
    if not match:
        raise ValueError(f"Could not find app_manifest_alias in {path}")
    out: dict[str, str] = {}
    for m in re.finditer(r'Self::([A-Za-z0-9_]+)\s*=>\s*"([^"]+)"', match.group(1)):
        out[m.group(1)] = m.group(2)
    return out


def extract_platform_family_aliases(path: Path) -> set[str]:
    text = path.read_text(encoding="utf-8")
    match = re.search(
        r"pub const fn surface_aliases\(self\).*?match self \{(.*?)\n\s*\}",
        text,
        re.S,
    )
    if not match:
        raise ValueError(f"Could not find surface_aliases in {path}")
    return set(re.findall(r'"([^"]+)"', match.group(1)))


def extract_profiles_mjs(path: Path) -> list[str]:
    text = path.read_text(encoding="utf-8")
    ids: list[str] = []

    def add(val: str) -> None:
        if val and not val.endswith("-") and val not in ids:
            ids.append(val)

    for m in re.finditer(r'\bid:\s*"([^"]+)"', text):
        add(m.group(1))
    for m in re.finditer(r'\bworld\(\s*"([^"]+)"', text):
        lang = m.group(1)
        add("zig-sdk" if lang == "zig" else f"{lang}-world")
    for m in re.finditer(r'\bprotocol\(\s*"([^"]+)"', text):
        add(f"roc-{m.group(1)}")
    for m in re.finditer(r'\bdesktop\(\s*"([^"]+)"', text):
        add(f"roc-{m.group(1)}")
    return ids


def extract_packaging_parity_surfaces(path: Path) -> list[str]:
    text = path.read_text(encoding="utf-8")
    match = re.search(r"LINE_SURFACES\s*=\s*\((.*?)\)", text, re.S)
    if not match:
        match = re.search(r"LINE_SURFACES\s*=\s*\[(.*?)\]", text, re.S)
    if not match:
        return []
    return re.findall(r'"([^"]+)"', match.group(1))


def main(argv: list[str]) -> int:
    repo_root, as_json = parse_args(argv)
    platforms_rs = repo_root / "pkgs/id/crates/id-caps/src/session_synth/platforms.rs"
    translatability_rs = repo_root / "pkgs/id/crates/id-render/src/translatability.rs"
    profiles_mjs = repo_root / "pkgs/id-explorer/platforms/profiles.mjs"
    parity_py = repo_root / "pkgs/id/scripts/roc_app_packaging_parity.py"

    builtin_variants = extract_enum_variants(platforms_rs, "BuiltinSurface")
    builtin_aliases = extract_builtin_surface_aliases(platforms_rs)
    family_variants = extract_enum_variants(translatability_rs, "PlatformFamily")
    family_aliases = extract_platform_family_aliases(translatability_rs)
    profile_ids = extract_profiles_mjs(profiles_mjs) if profiles_mjs.exists() else []
    parity_surfaces = extract_packaging_parity_surfaces(parity_py) if parity_py.exists() else []

    unmapped_builtin: list[str] = []
    for variant in builtin_variants:
        alias = builtin_aliases.get(variant, "")
        if alias and alias not in family_aliases:
            unmapped_builtin.append(f"{variant} ({alias})")

    unmapped_roc_profiles: list[str] = []
    non_roc_fixtures = {"rust-world", "zig-sdk", "flock-roc", "chip-8", "wasm-4", "roc-world-pure"}
    for pid in profile_ids:
        if pid in non_roc_fixtures:
            continue
        if pid not in family_aliases and pid not in builtin_aliases.values():
            unmapped_roc_profiles.append(pid)

    ok = len(unmapped_builtin) == 0 and len(unmapped_roc_profiles) == 0
    report = {
        "ok": ok,
        "builtin_surfaces": builtin_variants,
        "builtin_surface_aliases": builtin_aliases,
        "platform_families": family_variants,
        "platform_family_alias_count": len(family_aliases),
        "profile_ids": profile_ids,
        "packaging_parity_line_surfaces": parity_surfaces,
        "unmapped_builtin_surfaces": unmapped_builtin,
        "unmapped_roc_profiles": unmapped_roc_profiles,
    }

    if as_json:
        print(json.dumps(report, indent=2))
    else:
        print(f"BuiltinSurface ({len(builtin_variants)}): {', '.join(builtin_variants)}")
        print(f"PlatformFamily ({len(family_variants)}): {', '.join(family_variants)}")
        print(f"profiles.mjs ({len(profile_ids)}): {', '.join(profile_ids)}")
        if parity_surfaces:
            print(f"roc_app_packaging_parity LINE_SURFACES: {', '.join(parity_surfaces)}")
        if unmapped_builtin:
            print(f"DRIFT unmapped BuiltinSurface aliases: {', '.join(unmapped_builtin)}")
        if unmapped_roc_profiles:
            print(f"DRIFT unmapped profiles.mjs IDs: {', '.join(unmapped_roc_profiles)}")
        print("OK: platform taxonomy aligned." if ok else "FAIL: platform taxonomy drift detected.")
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
