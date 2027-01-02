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
import re
import shutil
import subprocess
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[3]
META_JSON = REPO_ROOT / "pkgs" / "id-explorer" / "src" / "app-metadata.json"
OUT_DIR = REPO_ROOT / "pkgs" / "id-explorer" / "store" / "cabinet-icons"
PROFILES_MJS = REPO_ROOT / "pkgs" / "id-explorer" / "platforms" / "profiles.mjs"

GENRES_DIR = OUT_DIR / "genres"

PALETTES = {
    "featured": [("#141b38", "#78f0bd", "#ffcf63", "#2b3b6e"), ("#241133", "#ff7eb6", "#72f5f2", "#47215e")],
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
    "music": '<circle cx="25" cy="39" r="3.5" fill="{p}"/><circle cx="39" cy="36" r="3.5" fill="{a}"/><path d="M28 39V26l14-3v13" fill="none" stroke="{p}" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>',
    "dev-tool": '<rect x="18" y="24" width="28" height="20" rx="2" fill="none" stroke="{p}" stroke-width="1.8"/><path d="M22 30l4 4-4 4M29 38h9" fill="none" stroke="{a}" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>',
    "productivity": '<rect x="19" y="24" width="6" height="6" rx="1" fill="{a}"/><rect x="28" y="25.5" width="16" height="3" rx="1" fill="{p}"/><rect x="19" y="33" width="6" height="6" rx="1" fill="none" stroke="{p}" stroke-width="1.6"/><rect x="28" y="34.5" width="14" height="3" rx="1" fill="{p}" opacity="0.75"/>',
    "calculator": '<rect x="21" y="23" width="22" height="22" rx="2" fill="none" stroke="{p}" stroke-width="1.8"/><rect x="24" y="26" width="16" height="5" rx="1" fill="{a}"/><circle cx="26.5" cy="35" r="1.7" fill="{p}"/><circle cx="32" cy="35" r="1.7" fill="{p}"/><circle cx="37.5" cy="35" r="1.7" fill="{a}"/><circle cx="26.5" cy="40.5" r="1.7" fill="{p}"/><circle cx="32" cy="40.5" r="1.7" fill="{p}"/><circle cx="37.5" cy="40.5" r="1.7" fill="{a}"/>',
    "adventure": '<circle cx="32" cy="34" r="9.5" fill="none" stroke="{p}" stroke-width="1.8"/><polygon points="32,26 35,34 32,42 29,34" fill="{a}"/><circle cx="32" cy="34" r="2" fill="{p}"/>',
    "strategy": '<path d="M24 41h16v-3l-2-2v-7h2v-5h-3v2h-3v-2h-4v2h-3v-2h-3v5h2v7l-2 2z" fill="none" stroke="{p}" stroke-width="1.8" stroke-linejoin="round"/><rect x="30" y="33" width="4" height="8" fill="{a}"/>',
    "platform": '<rect x="17" y="38" width="12" height="4" rx="1" fill="{p}"/><rect x="33" y="32" width="14" height="4" rx="1" fill="{p}"/><circle cx="24" cy="32" r="3.2" fill="{a}"/><path d="M27 30q5-6 10-1" fill="none" stroke="{a}" stroke-width="1.6" stroke-dasharray="2 2"/>',
    "default": '<polygon points="32,24 41,29 41,39 32,44 23,39 23,29" fill="none" stroke="{p}" stroke-width="2"/><polygon points="32,29 37,32 37,36 32,39 27,36 27,32" fill="{a}"/>',
}

GENRE_TO_MOTIF = {
    "arcade": "arcade",
    "action": "arcade",
    "beat-em-up": "arcade",
    "fighting": "arcade",
    "bullet-heaven": "arcade",
    "survivors-like": "arcade",
    "replay-overlay": "arcade",
    "maze": "arcade",
    "action-roguelike": "roguelike",
    "roguelike": "roguelike",
    "dungeon-crawler": "roguelike",
    "rpg": "roguelike",
    "board": "board",
    "tabletop": "board",
    "card": "card",
    "deckbuilder": "card",
    "dice": "dice",
    "push-your-luck": "dice",
    "puzzle": "puzzle",
    "logic": "puzzle",
    "mmorpg": "mmorpg",
    "bbs-door": "mmorpg",
    "programming": "programming",
    "bot-wars": "programming",
    "cybersecurity": "dev-tool",
    "dev-tool": "dev-tool",
    "simulation": "simulation",
    "falling-sand": "simulation",
    "automation": "simulation",
    "sandbox": "simulation",
    "social": "social",
    "collaboration": "social",
    "music": "music",
    "productivity": "productivity",
    "calculator": "calculator",
    "economy": "calculator",
    "adventure": "adventure",
    "indie": "adventure",
    "strategy": "strategy",
    "tactics": "strategy",
    "platform": "platform",
    "platformer": "platform",
    "precision-platformer": "platform",
    "utility": "utility",
    "everyday-tool": "utility",
    "default": "default",
}

CANONICAL_GENRES = (
    "arcade",
    "action",
    "action-roguelike",
    "adventure",
    "automation",
    "bbs-door",
    "beat-em-up",
    "board",
    "bot-wars",
    "bullet-heaven",
    "calculator",
    "card",
    "collaboration",
    "cybersecurity",
    "deckbuilder",
    "dev-tool",
    "dice",
    "dungeon-crawler",
    "economy",
    "everyday-tool",
    "falling-sand",
    "fighting",
    "indie",
    "logic",
    "maze",
    "mmorpg",
    "music",
    "platform",
    "precision-platformer",
    "productivity",
    "programming",
    "push-your-luck",
    "puzzle",
    "replay-overlay",
    "roguelike",
    "rpg",
    "sandbox",
    "simulation",
    "social",
    "strategy",
    "survivors-like",
    "tabletop",
    "tactics",
    "utility",
    "default",
)

BUILTIN_APPS = (
    {"id": "rally", "title": "Rally", "primaryGenre": "arcade", "genres": ["arcade", "action"], "category": "game", "qualityTier": "arcade"},
    {"id": "flight", "title": "Flight Simulator", "primaryGenre": "simulation", "genres": ["simulation", "sandbox"], "category": "simulation", "qualityTier": "featured"},
    {"id": "driftline", "title": "Driftline", "primaryGenre": "arcade", "genres": ["arcade", "action"], "category": "game", "qualityTier": "featured"},
    {"id": "garden", "title": "Bloom Commons", "primaryGenre": "simulation", "genres": ["simulation", "social"], "category": "game", "qualityTier": "featured"},
    {"id": "super", "title": "Super", "primaryGenre": "social", "genres": ["social", "arcade"], "category": "social", "qualityTier": "featured"},
    {"id": "crew-calls", "title": "Crew Calls", "primaryGenre": "collaboration", "genres": ["collaboration", "productivity"], "category": "social", "qualityTier": "utility"},
    {"id": "signal-loom", "title": "Signal Loom", "primaryGenre": "puzzle", "genres": ["puzzle", "logic"], "category": "game", "qualityTier": "arcade"},
    {"id": "table-workshop", "title": "Table Workshop", "primaryGenre": "productivity", "genres": ["productivity", "utility"], "category": "tool", "qualityTier": "utility"},
    {"id": "peers", "title": "Compare Copies", "primaryGenre": "dev-tool", "genres": ["dev-tool", "utility"], "category": "tool", "qualityTier": "utility"},
    {"id": "graph", "title": "Connections", "primaryGenre": "productivity", "genres": ["productivity", "collaboration"], "category": "tool", "qualityTier": "utility"},
    {"id": "lanterns", "title": "Lanterns", "primaryGenre": "arcade", "genres": ["arcade", "puzzle"], "category": "game", "qualityTier": "arcade"},
    {"id": "web-wasm", "title": "Web Runtime", "primaryGenre": "dev-tool", "genres": ["dev-tool", "programming"], "category": "tool", "qualityTier": "utility"},
    {"id": "hnefatafl", "title": "Hnefatafl", "primaryGenre": "board", "genres": ["board", "strategy"], "category": "game", "qualityTier": "arcade"},
    {"id": "quiet-march", "title": "Quiet March", "primaryGenre": "strategy", "genres": ["strategy", "tactics"], "category": "game", "qualityTier": "arcade"},
    {"id": "super-backroom-pool", "title": "Backroom Pool Table", "primaryGenre": "arcade", "genres": ["arcade", "simulation"], "category": "game", "qualityTier": "warehouse"},
    {"id": "powerboat", "title": "Wake Thunder", "primaryGenre": "arcade", "genres": ["arcade", "action"], "category": "game", "qualityTier": "featured"},
)


HANDCRAFTED_BUILTIN_IDS = frozenset({
    "powder-gates",
    "skyline-roll",
    "summit-circuit",
    "windward",
})

# Bespoke game SVGs that live in app-metadata.json / pkgs/id/apps/ and must be
# preserved (validated for existence, XML validity, and aria-label) instead of
# overwritten by render_svg(). Kept separate from HANDCRAFTED_BUILTIN_IDS.
BESPOKE_GAME_ICON_IDS = frozenset({
    "bubble-keep",
    "ember-quest",
    "girder-climb",
    "star-swarm",
})

BUILTIN_PLATFORMS = (
    {"id": "roc-world", "title": "Plaza World", "primaryGenre": "platform", "genres": ["platform", "dev-tool"], "category": "tool", "qualityTier": "utility"},
    {"id": "roc-world-pure", "title": "Pure World", "primaryGenre": "platform", "genres": ["platform", "dev-tool"], "category": "tool", "qualityTier": "utility"},
    {"id": "rust-world", "title": "Rust World SDK", "primaryGenre": "platform", "genres": ["platform", "dev-tool"], "category": "tool", "qualityTier": "utility"},
    {"id": "zig-sdk", "title": "Zig Guest SDK", "primaryGenre": "platform", "genres": ["platform", "dev-tool"], "category": "tool", "qualityTier": "utility"},
    {"id": "roc-stdio", "title": "Terminal", "primaryGenre": "platform", "genres": ["platform", "dev-tool"], "category": "tool", "qualityTier": "utility"},
    {"id": "roc-html", "title": "HTML", "primaryGenre": "platform", "genres": ["platform", "dev-tool"], "category": "tool", "qualityTier": "utility"},
    {"id": "roc-gopher", "title": "Gopher", "primaryGenre": "platform", "genres": ["platform", "dev-tool"], "category": "tool", "qualityTier": "utility"},
    {"id": "roc-gemini", "title": "Gemini", "primaryGenre": "platform", "genres": ["platform", "dev-tool"], "category": "tool", "qualityTier": "utility"},
    {"id": "roc-telnet", "title": "Telnet", "primaryGenre": "platform", "genres": ["platform", "dev-tool"], "category": "tool", "qualityTier": "utility"},
    {"id": "roc-ssh", "title": "SSH", "primaryGenre": "platform", "genres": ["platform", "dev-tool"], "category": "tool", "qualityTier": "utility"},
    {"id": "roc-egui", "title": "egui", "primaryGenre": "platform", "genres": ["platform", "productivity"], "category": "tool", "qualityTier": "utility"},
    {"id": "roc-iced", "title": "Iced", "primaryGenre": "platform", "genres": ["platform", "productivity"], "category": "tool", "qualityTier": "utility"},
    {"id": "chip-8", "title": "CHIP-8", "primaryGenre": "platform", "genres": ["platform", "programming"], "category": "tool", "qualityTier": "utility"},
    {"id": "wasm-4", "title": "WASM-4", "primaryGenre": "platform", "genres": ["platform", "arcade"], "category": "tool", "qualityTier": "utility"},
    {"id": "flock-roc", "title": "Flock Observatory", "primaryGenre": "platform", "genres": ["platform", "simulation"], "category": "tool", "qualityTier": "utility"},
)


def load_platform_profile_ids(profiles_path: Path = PROFILES_MJS) -> list[str]:
    if not profiles_path.is_file():
        return []
    node_bin = shutil.which("node")
    if node_bin:
        proc = subprocess.run(
            [
                node_bin,
                "--input-type=module",
                "-e",
                f"import {{ profiles }} from {json.dumps(profiles_path.as_uri())}; console.log(JSON.stringify(profiles.map(p => p.id)));",
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        if proc.returncode == 0:
            ids = json.loads(proc.stdout)
            if isinstance(ids, list) and all(isinstance(x, str) for x in ids):
                return ids
    text = profiles_path.read_text(encoding="utf-8")
    ids: list[str] = []
    for m in re.finditer(r'world\("([a-z0-9-]+)"', text):
        lang = m.group(1)
        ids.append("zig-sdk" if lang == "zig" else f"{lang}-world")
    for m in re.finditer(r'protocol\("([a-z0-9-]+)"', text):
        ids.append(f"roc-{m.group(1)}")
    for m in re.finditer(r'desktop\("([a-z0-9-]+)"', text):
        ids.append(f"roc-{m.group(1)}")
    for m in re.finditer(r'\bid\s*:\s*"([a-z0-9-]+)"', text):
        ids.append(m.group(1))
    return ids


def validate_handcrafted_svg(target: Path, app_id: str) -> str | None:
    if not target.is_file():
        return f"{app_id} (missing handcrafted SVG)"
    content = target.read_text(encoding="utf-8").strip()
    if not content:
        return f"{app_id} (empty handcrafted SVG)"
    try:
        root = ET.fromstring(content)
    except ET.ParseError as exc:
        return f"{app_id} (invalid XML: {exc})"
    if not root.tag.endswith("svg"):
        return f"{app_id} (root tag is {root.tag}, expected svg)"
    if not (root.attrib.get("aria-label") or "").strip():
        return f"{app_id} (missing aria-label)"
    return None


def pick_motif(row: dict) -> str:
    primary = row.get("primaryGenre")
    if isinstance(primary, str) and primary in GENRE_TO_MOTIF:
        return GENRE_TO_MOTIF[primary]
    for genre in row.get("genres", []):
        if genre in GENRE_TO_MOTIF:
            return GENRE_TO_MOTIF[genre]
    cat = row.get("category", "utility")
    if cat == "social":
        return "social"
    if cat == "simulation":
        return "simulation"
    if cat == "tool":
        return "dev-tool"
    if cat == "utility":
        return "utility"
    if cat == "game":
        return "arcade"
    return "default"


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


def render_genre_svg(genre: str) -> str:
    label_title = "Cabinet" if genre == "default" else genre.replace("-", " ").title()
    tier = "utility" if genre in ("utility", "everyday-tool", "calculator", "productivity", "dev-tool", "music", "collaboration") else "arcade"
    return render_svg({
        "id": f"genre-{genre}",
        "title": label_title,
        "primaryGenre": genre,
        "genres": [genre],
        "category": "utility" if tier == "utility" else "game",
        "qualityTier": tier,
    })


def collect_app_rows(meta: dict) -> dict[str, dict]:
    merged = dict(meta)
    for row in BUILTIN_APPS:
        merged.setdefault(row["id"], row)
    for row in BUILTIN_PLATFORMS:
        merged.setdefault(row["id"], row)
    return merged


def collect_genres(meta: dict) -> list[str]:
    genres = set(CANONICAL_GENRES)
    for row in collect_app_rows(meta).values():
        primary = row.get("primaryGenre")
        if isinstance(primary, str) and primary:
            genres.add(primary)
        for g in row.get("genres", []):
            if isinstance(g, str) and g:
                genres.add(g)
    return sorted(genres)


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
    profile_ids = load_platform_profile_ids()
    builtin_platform_ids = [row["id"] for row in BUILTIN_PLATFORMS]
    if profile_ids and set(profile_ids) != set(builtin_platform_ids):
        missing = sorted(set(profile_ids) - set(builtin_platform_ids))
        extra = sorted(set(builtin_platform_ids) - set(profile_ids))
        print(
            f"generate_cabinet_icons: BUILTIN_PLATFORMS out of sync with {PROFILES_MJS} "
            f"(missing={missing}, extra={extra})",
            file=sys.stderr,
        )
        return 1
    meta = json.loads(META_JSON.read_text(encoding="utf-8"))
    app_rows = collect_app_rows(meta)
    genres = collect_genres(meta)
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    GENRES_DIR.mkdir(parents=True, exist_ok=True)
    missing_or_stale = []
    generated_count = 0
    for app_id, row in sorted(app_rows.items()):
        if app_id in BESPOKE_GAME_ICON_IDS:
            continue
        generated_count += 1
        svg = render_svg(row)
        target = OUT_DIR / f"{app_id}.svg"
        if args.check:
            if not target.is_file() or target.read_text(encoding="utf-8") != svg:
                missing_or_stale.append(app_id)
        else:
            target.write_text(svg, encoding="utf-8")
    for app_id in sorted(HANDCRAFTED_BUILTIN_IDS | BESPOKE_GAME_ICON_IDS):
        target = OUT_DIR / f"{app_id}.svg"
        err = validate_handcrafted_svg(target, app_id)
        if err:
            missing_or_stale.append(err)
    for genre in genres:
        svg = render_genre_svg(genre)
        target = GENRES_DIR / f"{genre}.svg"
        if args.check:
            if not target.is_file() or target.read_text(encoding="utf-8") != svg:
                missing_or_stale.append(f"genres/{genre}")
        else:
            target.write_text(svg, encoding="utf-8")
    if args.check:
        if missing_or_stale:
            print(f"generate_cabinet_icons: missing/stale {len(missing_or_stale)} icons: {', '.join(missing_or_stale[:10])}", file=sys.stderr)
            return 1
        print(
            f"cabinet icons ok: {generated_count} generated app SVGs "
            f"({len(BUILTIN_APPS)} built-ins + {len(BUILTIN_PLATFORMS)} platforms) "
            f"+ {len(BESPOKE_GAME_ICON_IDS)} bespoke game SVGs "
            f"+ {len(HANDCRAFTED_BUILTIN_IDS)} handcrafted SVGs + {len(genres)} genre SVGs"
        )
        return 0
    if missing_or_stale:
        print(f"generate_cabinet_icons: handcrafted SVG validation failed: {', '.join(missing_or_stale)}", file=sys.stderr)
        return 1
    print(
        f"wrote {generated_count} app SVGs "
        f"({len(BUILTIN_APPS)} built-ins + {len(BUILTIN_PLATFORMS)} platforms), "
        f"verified {len(BESPOKE_GAME_ICON_IDS)} bespoke game SVGs "
        f"and {len(HANDCRAFTED_BUILTIN_IDS)} handcrafted SVGs, "
        f"and wrote {len(genres)} genre fallback SVGs to {OUT_DIR}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
