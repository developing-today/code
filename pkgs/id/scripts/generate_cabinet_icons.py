#!/usr/bin/env python3
"""Generate crisp bespoke mini arcade cabinet SVG icons for every app in app-metadata.json.

Argument contract (#3352):
  Every argument is declared and parsed strictly before any file write.
  Unknown flags or stray positionals exit with code 2.

Usage:
  generate_cabinet_icons.py --write
  generate_cabinet_icons.py --check
"""

from __future__ import annotations

import argparse
import hashlib
import html
import json
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[3]
META_JSON = REPO_ROOT / "pkgs" / "id-explorer" / "src" / "app-metadata.json"
OUT_DIR = REPO_ROOT / "pkgs" / "id-explorer" / "store" / "cabinet-icons"

PALETTES = {
    "flagship": [("#141b38", "#78f0bd", "#ffcf63", "#2b3b6e"), ("#241133", "#ff7eb6", "#72f5f2", "#47215e")],
    "arcade": [("#0f2230", "#63f6f3", "#ff9a52", "#1f3e52"), ("#211430", "#b89aff", "#78f0bd", "#382252")],
    "warehouse": [("#1b2530", "#84ffb0", "#ffca55", "#2d3d4f"), ("#261c2e", "#f7b267", "#79c7ff", "#3d2c4a")],
    "utility": [("#162133", "#8ab4f8", "#78f0bd", "#253652"), ("#1d242e", "#a8dadc", "#ffd166", "#2f3a4a")],
}

MOTIFS = {
    "arcade": '<rect x="18" y="25" width="4" height="4" fill="{a}"/><rect x="42" y="25" width="4" height="4" fill="{a}"/><rect x="28" y="37" width="8" height="3" fill="{p}"/><circle cx="32" cy="30" r="2.2" fill="{a}"/>',
    "roguelike": '<path d="M32 23l9 6v10l-9 5-9-5V29z" fill="none" stroke="{p}" stroke-width="2"/><circle cx="32" cy="33" r="3" fill="{a}"/>',
    "board": '<rect x="20" y="23" width="6" height="6" fill="{p}"/><rect x="32" y="23" width="6" height="6" fill="{p}"/><rect x="26" y="29" width="6" height="6" fill="{a}"/><rect x="38" y="29" width="6" height="6" fill="{p}"/><rect x="20" y="35" width="6" height="6" fill="{a}"/><rect x="32" y="35" width="6" height="6" fill="{a}"/>',
    "card": '<rect x="21" y="23" width="12" height="17" rx="2" fill="{p}" opacity="0.9"/><rect x="31" y="26" width="12" height="17" rx="2" fill="{a}"/>',
    "dice": '<rect x="23" y="24" width="18" height="18" rx="3" fill="none" stroke="{p}" stroke-width="2"/><circle cx="28" cy="29" r="2" fill="{a}"/><circle cx="36" cy="37" r="2" fill="{a}"/><circle cx="32" cy="33" r="2" fill="{p}"/>',
    "puzzle": '<rect x="19" y="24" width="11" height="8" rx="1" fill="{p}"/><rect x="34" y="24" width="11" height="8" rx="1" fill="{a}"/><rect x="19" y="35" width="11" height="8" rx="1" fill="{a}"/><rect x="34" y="35" width="11" height="8" rx="1" fill="{p}"/>',
    "mmorpg": '<path d="M23 41l9-18 9 18z" fill="none" stroke="{a}" stroke-width="2"/><circle cx="32" cy="33" r="3" fill="{p}"/>',
    "programming": '<path d="M24 27l-5 6 5 6M40 27l5 6-5 6M34 25l-4 16" fill="none" stroke="{p}" stroke-width="2" stroke-linecap="round"/>',
    "simulation": '<circle cx="26" cy="37" r="3" fill="{p}"/><circle cx="33" cy="33" r="4" fill="{a}"/><circle cx="40" cy="28" r="2.5" fill="{p}"/><circle cx="23" cy="29" r="2" fill="{a}"/>',
    "utility": '<rect x="19" y="24" width="26" height="5" rx="1" fill="{a}"/><rect x="19" y="32" width="18" height="3" rx="1" fill="{p}"/><rect x="19" y="38" width="22" height="3" rx="1" fill="{p}" opacity="0.7"/>',
    "social": '<rect x="19" y="24" width="20" height="12" rx="3" fill="{p}"/><rect x="27" y="32" width="18" height="10" rx="3" fill="{a}"/>',
}


def pick_motif(row: dict) -> str:
    genres = set(row.get("genres", []))
    cat = row.get("category", "utility")
    for key in ("mmorpg", "programming", "roguelike", "board", "card", "dice", "puzzle", "arcade", "simulation"):
        if key in genres:
            return key
    if cat == "social":
        return "social"
    if cat in ("utility", "tool"):
        return "utility"
    return "arcade"


def render_svg(row: dict) -> str:
    app_id = row["id"]
    h = int(hashlib.blake2b(app_id.encode("utf-8"), digest_size=4).hexdigest(), 16)
    tier = row.get("qualityTier", "warehouse")
    body_bg, primary, accent, trim = PALETTES.get(tier, PALETTES["warehouse"])[h % 2]
    label_raw = row.get("title", app_id).upper()
    label = html.escape(label_raw[:11])
    motif_key = pick_motif(row)
    motif = MOTIFS[motif_key].format(p=primary, a=accent)
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 80" width="64" height="80" role="img" aria-label="{html.escape(row.get("title", app_id))}">'
        f'<rect x="6" y="4" width="52" height="72" rx="6" fill="{body_bg}" stroke="{trim}" stroke-width="2.5"/>'
        f'<rect x="10" y="8" width="44" height="11" rx="2" fill="{accent}"/>'
        f'<text x="32" y="16" text-anchor="middle" font-family="ui-monospace,monospace" font-size="6.4" font-weight="700" fill="{body_bg}">{label}</text>'
        f'<rect x="12" y="21" width="40" height="26" rx="3" fill="#070c17" stroke="{trim}" stroke-width="1.5"/>'
        f'{motif}'
        f'<rect x="10" y="50" width="44" height="9" rx="2" fill="{trim}"/>'
        f'<line x1="20" y1="53" x2="20" y2="47" stroke="#d8e3f0" stroke-width="2"/>'
        f'<circle cx="20" cy="46.5" r="2.8" fill="#ff6b6b"/>'
        f'<circle cx="36" cy="54.5" r="2.3" fill="{primary}"/>'
        f'<circle cx="43" cy="54.5" r="2.3" fill="{accent}"/>'
        f'<rect x="24" y="63" width="16" height="9" rx="1.5" fill="#0a101d" stroke="{trim}" stroke-width="1.2"/>'
        f'<rect x="29" y="65" width="2" height="5" fill="{accent}"/>'
        f'<rect x="34" y="65" width="2" height="5" fill="{accent}"/>'
        f'</svg>\n'
    )


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(allow_abbrev=False, description="Generate mini arcade cabinet SVG icons.")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--write", action="store_true")
    mode.add_argument("--check", action="store_true")
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(sys.argv[1:] if argv is None else argv)
    if not META_JSON.is_file():
        print(f"generate_cabinet_icons: missing {META_JSON}; run enrich_app_metadata.py --write first", file=sys.stderr)
        return 1
    meta = json.loads(META_JSON.read_text(encoding="utf-8"))
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    missing_or_stale = []
    for app_id, row in sorted(meta.items()):
        svg = render_svg(row)
        target = OUT_DIR / f"{app_id}.svg"
        if args.check:
            if not target.is_file() or target.read_text(encoding="utf-8") != svg:
                missing_or_stale.append(app_id)
        else:
            target.write_text(svg, encoding="utf-8")
    if args.check:
        if missing_or_stale:
            print(f"generate_cabinet_icons: missing/stale {len(missing_or_stale)} icons: {', '.join(missing_or_stale[:10])}", file=sys.stderr)
            return 1
        print(f"cabinet icons ok: {len(meta)} SVGs")
        return 0
    print(f"wrote {len(meta)} mini arcade cabinet SVGs to {OUT_DIR}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
