#!/usr/bin/env python3
"""Maintain the append-only immutable Super warehouse cabinet registry.

Argument contract (#3352):
  Every argument is declared and parsed strictly before any file write.
  Unknown flags, stray positionals, or invalid modes exit with code 2.

Usage:
  sync_cabinet_registry.py --write
  sync_cabinet_registry.py --check
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[3]
PACKAGED_JSON = REPO_ROOT / "pkgs" / "id-explorer" / "src" / "packaged.json"
REGISTRY_MJS = REPO_ROOT / "pkgs" / "id-explorer" / "super" / "cabinet-registry.mjs"

# Exact initial front-bank order from pkgs/id-explorer/super/play.mjs so existing
# (0,0) Arcade/Warehouse placements stay pinned permanently.
FRONT_BANK = [
    "rally", "driftline", "aurora-reach", "sky-courier", "asteroids", "comet-rally",
    "cave-copter", "bricks", "brass-darts", "artillery-wind", "checkers", "chess",
    "backgammon", "bridge", "battleship", "crank-castle", "burrow-bell", "dockyard-dash",
    "domino-topple", "falling-sand-lab", "garden", "freecell", "connect-four", "ant-colony-sim",
]
EXTRA_WEB_APPS = [
    "flight", "crew-calls", "signal-loom", "table-workshop", "peers", "graph", "lanterns",
    "powder-gates", "skyline-roll", "summit-circuit", "windward", "warehouse-sim",
    # Epic #31813 + Round 2 retro system console cabinets (chip8 is already pinned at index 51).
    "dos", "gb", "gba", "gbc", "genesis", "glulx", "liko12", "lowres-nx", "makecode-arcade",
    "microw8", "n64", "nes", "pico8", "psx", "pyxel", "snes", "superchip", "tic80", "uxn",
    "vircon32", "wasm4", "xochip", "zmachine", "zzt",
]

ARRAY_RE = re.compile(r"export const CABINET_REGISTRY = Object\.freeze\((\[[\s\S]*?\])\);", re.M)


def load_existing_registry() -> list[str]:
    if not REGISTRY_MJS.is_file():
        return []
    text = REGISTRY_MJS.read_text(encoding="utf-8")
    m = ARRAY_RE.search(text)
    if not m:
        raise ValueError(f"Could not parse CABINET_REGISTRY in {REGISTRY_MJS}")
    data = json.loads(m.group(1))
    if not isinstance(data, list) or not all(isinstance(x, str) for x in data):
        raise ValueError("CABINET_REGISTRY must be a JSON array of strings")
    return data


def load_current_ids() -> list[str]:
    packaged = json.loads(PACKAGED_JSON.read_text(encoding="utf-8"))
    ids = [row["id"] for row in packaged if row.get("id") and row["id"] != "super"]
    for extra in EXTRA_WEB_APPS:
        if extra not in ids:
            ids.append(extra)
    return sorted(set(ids))


def render_registry(ids: list[str]) -> str:
    formatted = json.dumps(ids, indent=2)
    return (
        "// Append-only immutable cabinet index registry for Super Warehouse.\n"
        "// Existing IDs NEVER change index between runs; new apps only append.\n"
        "// Managed by pkgs/id/scripts/sync_cabinet_registry.py (--write / --check).\n"
        f"export const CABINET_REGISTRY = Object.freeze({formatted});\n"
        "export const CABINET_INDEX = Object.freeze(\n"
        "  Object.fromEntries(CABINET_REGISTRY.map((id, index) => [id, index]))\n"
        ");\n"
    )


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(allow_abbrev=False, description="Sync append-only Super cabinet registry.")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--write", action="store_true", help="Append any new app IDs without moving existing ones.")
    mode.add_argument("--check", action="store_true", help="Verify registry contains all apps with zero duplicates.")
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(sys.argv[1:] if argv is None else argv)
    existing = load_existing_registry()
    if len(existing) != len(set(existing)):
        print("cabinet-registry: duplicate IDs detected", file=sys.stderr)
        return 1
    current = load_current_ids()

    if not existing:
        merged = list(FRONT_BANK)
        seen = set(merged)
        for app_id in current:
            if app_id not in seen:
                merged.append(app_id)
                seen.add(app_id)
    else:
        merged = list(existing)
        seen = set(merged)
        for app_id in current:
            if app_id not in seen:
                merged.append(app_id)
                seen.add(app_id)

    if args.check:
        if not existing:
            print("cabinet-registry: missing file; run --write", file=sys.stderr)
            return 1
        missing = [x for x in current if x not in set(existing)]
        if missing:
            print(f"cabinet-registry: missing app IDs: {', '.join(missing)}", file=sys.stderr)
            return 1
        print(f"cabinet-registry ok: {len(existing)} pinned entries")
        return 0

    # Assert strict append-only invariant: every previous index is unchanged.
    for idx, app_id in enumerate(existing):
        if merged[idx] != app_id:
            raise AssertionError(f"Immutable index violated at {idx}: {app_id} != {merged[idx]}")

    REGISTRY_MJS.write_text(render_registry(merged), encoding="utf-8")
    added = len(merged) - len(existing)
    print(f"cabinet-registry wrote {len(merged)} entries (+{added} appended)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
