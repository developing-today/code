#!/usr/bin/env python3
"""Deterministic screenshot and animated demo-frame generator for ID apps.

Produces compact, deterministic visual preview assets for every app under
pkgs/id/apps/* using Pillow (PIL):
  - pkgs/id-explorer/store/screenshots/<app_id>.png (320x200 indexed PNG)
  - pkgs/id-explorer/store/demos/<app_id>.gif (160x100 4-frame animated GIF89a)
  - pkgs/id-explorer/store/demos/<app_id>/frame-01.png .. frame-03.png (160x100 indexed PNG)

Each render reads the app's real app.toml metadata (name, description,
primary_genre, genres, platforms.supported), optional app-metadata.json entry,
and extracts control/command signals from the app's source files.

CLI argument contract (#3352):
  Usage: generate_app_media.py (--write | --check) [--apps-dir PATH] [--store-dir PATH] [--app ID] [--limit N] [--help]
  - Boolean flags: --write, --check, -h, --help
  - Value options: --apps-dir, --store-dir, --app (repeatable), --limit (also --opt=value)
  - Exactly one of --write or --check is required.
  - Unknown flags, missing/invalid values, conflicting flags, and stray
    positionals exit 2 before any file I/O.

Exit codes:
  0  --write succeeded, or --check matched expected files on disk.
  1  --check detected missing or out-of-date media assets.
  2  Usage error or missing required input directory.
"""

from __future__ import annotations

import hashlib
import io
import json
import re
import sys
import tomllib
from dataclasses import dataclass, field
from pathlib import Path
from typing import Dict, List, Optional, Sequence, Tuple

from PIL import Image, ImageDraw, ImageFont

REPO_ROOT = Path(__file__).resolve().parents[3]
DEFAULT_APPS_DIR = REPO_ROOT / "pkgs" / "id" / "apps"
DEFAULT_STORE_DIR = REPO_ROOT / "pkgs" / "id-explorer" / "store"
DEFAULT_METADATA_PATH = REPO_ROOT / "pkgs" / "id-explorer" / "src" / "app-metadata.json"

SHOT_W, SHOT_H = 320, 200
DEMO_W, DEMO_H = 160, 100
FRAME_COUNT = 3
DEMO_DURATION_MS = 450

PLATFORM_SHORT = {
    "roc-web-wasm": "WEB",
    "roc-world": "WORLD",
    "roc-stdio": "STDIO",
    "roc-html": "HTML",
    "roc-gopher": "GOPHER",
    "roc-gemini": "GEMINI",
    "roc-telnet": "TELNET",
    "roc-ssh": "SSH",
}

GENRE_PALETTES: Dict[str, Tuple[Tuple[int, int, int], Tuple[int, int, int], Tuple[int, int, int], Tuple[int, int, int]]] = {
    "arcade": ((12, 20, 34), (24, 42, 68), (88, 240, 224), (255, 166, 86)),
    "action": ((22, 14, 30), (46, 26, 58), (255, 118, 150), (112, 240, 212)),
    "roguelike": ((18, 16, 24), (38, 32, 52), (240, 198, 92), (168, 130, 255)),
    "dungeon-crawler": ((18, 16, 24), (38, 32, 52), (240, 198, 92), (168, 130, 255)),
    "rpg": ((18, 22, 36), (34, 46, 72), (132, 220, 144), (255, 208, 102)),
    "board": ((18, 32, 26), (34, 62, 48), (244, 232, 196), (232, 152, 74)),
    "tabletop": ((18, 32, 26), (34, 62, 48), (244, 232, 196), (232, 152, 74)),
    "card": ((16, 36, 30), (26, 68, 54), (255, 250, 238), (238, 98, 112)),
    "deckbuilder": ((16, 36, 30), (26, 68, 54), (255, 250, 238), (238, 98, 112)),
    "dice": ((28, 20, 34), (54, 38, 66), (255, 216, 102), (118, 224, 255)),
    "puzzle": ((16, 24, 44), (30, 46, 82), (118, 214, 255), (255, 196, 92)),
    "logic": ((16, 24, 44), (30, 46, 82), (118, 214, 255), (255, 196, 92)),
    "calculator": ((18, 26, 34), (32, 46, 58), (132, 248, 180), (255, 208, 96)),
    "economy": ((18, 26, 34), (32, 46, 58), (132, 248, 180), (255, 208, 96)),
    "productivity": ((18, 24, 38), (32, 44, 68), (136, 192, 255), (120, 240, 188)),
    "collaboration": ((18, 24, 38), (32, 44, 68), (136, 192, 255), (255, 194, 102)),
    "social": ((24, 18, 38), (44, 34, 68), (168, 208, 255), (255, 146, 188)),
    "music": ((24, 14, 32), (48, 26, 64), (255, 128, 204), (114, 245, 232)),
    "simulation": ((14, 28, 36), (24, 52, 66), (132, 242, 172), (255, 192, 92)),
    "sandbox": ((14, 28, 36), (24, 52, 66), (132, 242, 172), (255, 192, 92)),
    "dev-tool": ((14, 20, 26), (26, 36, 48), (120, 240, 172), (120, 192, 255)),
    "programming": ((14, 20, 26), (26, 36, 48), (120, 240, 172), (255, 204, 102)),
    "cybersecurity": ((12, 20, 22), (20, 42, 44), (96, 250, 168), (255, 118, 118)),
    "strategy": ((22, 26, 36), (40, 48, 66), (255, 206, 108), (128, 202, 255)),
    "tactics": ((22, 26, 36), (40, 48, 66), (255, 206, 108), (128, 202, 255)),
    "platform": ((14, 26, 42), (26, 48, 78), (122, 232, 255), (255, 192, 96)),
    "adventure": ((18, 28, 34), (32, 50, 58), (244, 212, 118), (118, 226, 192)),
    "utility": ((18, 26, 38), (32, 44, 64), (144, 196, 255), (124, 240, 188)),
}
DEFAULT_PALETTE = ((16, 22, 36), (30, 42, 66), (116, 230, 216), (255, 198, 102))

CMD_RE = re.compile(r'["\'](left|right|up|down|fire|pause|reset|next|help|hint|move|step|play|start|roll|deal|hit|stand|fold|solve|undo|redo|add|save|open|calc|run|scan|hack|shield|jump|dash|endless)["\']', re.I)


@dataclass(frozen=True)
class CliOptions:
    mode: str
    apps_dir: Path
    store_dir: Path
    only_apps: Tuple[str, ...] = field(default_factory=tuple)
    limit: Optional[int] = None
    show_help: bool = False


def parse_args(argv: Sequence[str]) -> CliOptions:
    write_flag = False
    check_flag = False
    show_help = False
    apps_dir: Optional[Path] = None
    store_dir: Optional[Path] = None
    only_apps: List[str] = []
    limit: Optional[int] = None

    def take_val(idx: int, opt: str) -> Tuple[str, int]:
        if idx + 1 >= len(argv) or not argv[idx + 1] or argv[idx + 1].startswith("-"):
            raise ValueError(f"Option '{opt}' requires a non-empty value")
        return argv[idx + 1], idx + 2

    i = 0
    while i < len(argv):
        arg = argv[i]
        if arg in ("-h", "--help"):
            show_help = True
            i += 1
        elif arg == "--write":
            if write_flag:
                raise ValueError("Duplicate flag '--write'")
            write_flag = True
            i += 1
        elif arg == "--check":
            if check_flag:
                raise ValueError("Duplicate flag '--check'")
            check_flag = True
            i += 1
        elif arg == "--apps-dir":
            val, i = take_val(i, "--apps-dir")
            if apps_dir is not None:
                raise ValueError("Duplicate option '--apps-dir'")
            apps_dir = Path(val)
        elif arg.startswith("--apps-dir="):
            val = arg[len("--apps-dir=") :]
            if not val:
                raise ValueError("Option '--apps-dir=' requires a non-empty value")
            if apps_dir is not None:
                raise ValueError("Duplicate option '--apps-dir'")
            apps_dir = Path(val)
            i += 1
        elif arg == "--store-dir":
            val, i = take_val(i, "--store-dir")
            if store_dir is not None:
                raise ValueError("Duplicate option '--store-dir'")
            store_dir = Path(val)
        elif arg.startswith("--store-dir="):
            val = arg[len("--store-dir=") :]
            if not val:
                raise ValueError("Option '--store-dir=' requires a non-empty value")
            if store_dir is not None:
                raise ValueError("Duplicate option '--store-dir'")
            store_dir = Path(val)
            i += 1
        elif arg == "--app":
            val, i = take_val(i, "--app")
            only_apps.append(val)
        elif arg.startswith("--app="):
            val = arg[len("--app=") :]
            if not val:
                raise ValueError("Option '--app=' requires a non-empty value")
            only_apps.append(val)
            i += 1
        elif arg == "--limit":
            val, i = take_val(i, "--limit")
            if limit is not None:
                raise ValueError("Duplicate option '--limit'")
            try:
                limit = int(val)
            except ValueError as exc:
                raise ValueError(f"Invalid --limit value: {val!r}") from exc
            if limit < 1:
                raise ValueError("--limit must be >= 1")
        elif arg.startswith("--limit="):
            val = arg[len("--limit=") :]
            if not val:
                raise ValueError("Option '--limit=' requires a non-empty value")
            if limit is not None:
                raise ValueError("Duplicate option '--limit'")
            try:
                limit = int(val)
            except ValueError as exc:
                raise ValueError(f"Invalid --limit value: {val!r}") from exc
            if limit < 1:
                raise ValueError("--limit must be >= 1")
            i += 1
        elif arg.startswith("-"):
            raise ValueError(f"Unknown flag: {arg!r}")
        else:
            raise ValueError(f"Unexpected positional argument: {arg!r}")

    resolved_apps = apps_dir if apps_dir is not None else DEFAULT_APPS_DIR
    resolved_store = store_dir if store_dir is not None else DEFAULT_STORE_DIR
    if show_help:
        return CliOptions(mode="help", apps_dir=resolved_apps, store_dir=resolved_store, show_help=True)
    if write_flag and check_flag:
        raise ValueError("Options '--write' and '--check' are mutually exclusive")
    if not write_flag and not check_flag:
        raise ValueError("Must specify exactly one of '--write' or '--check'")
    return CliOptions(
        mode="write" if write_flag else "check",
        apps_dir=resolved_apps,
        store_dir=resolved_store,
        only_apps=tuple(only_apps),
        limit=limit,
        show_help=False,
    )


def print_usage() -> None:
    print(
        "Usage: generate_app_media.py (--write | --check) [--apps-dir PATH] [--store-dir PATH] [--app ID] [--limit N] [--help]\n"
        "  --write            Generate and write screenshots, animated GIFs, and demo keyframes.\n"
        "  --check            Verify existing media files match freshly generated bytes.\n"
        "  --apps-dir PATH    Override apps directory (default: pkgs/id/apps).\n"
        "  --store-dir PATH   Override store directory (default: pkgs/id-explorer/store).\n"
        "  --app ID           Generate/check only the specified app ID (repeatable).\n"
        "  --limit N          Limit to the first N apps (sorted).\n"
        "  -h, --help         Show this help message and exit 0.",
        file=sys.stderr,
    )


def _seed_int(app_id: str) -> int:
    digest = hashlib.sha256(app_id.encode("utf-8")).digest()
    return int.from_bytes(digest[:4], "big")


def _load_app_spec(app_dir: Path, metadata: Dict[str, dict]) -> dict:
    app_id = app_dir.name
    toml_path = app_dir / "app.toml"
    name = app_id.replace("-", " ").title()
    desc = ""
    primary_genre = "utility"
    genres: List[str] = []
    supported: List[str] = []
    kind = "roc-world"

    if toml_path.is_file():
        parsed = tomllib.loads(toml_path.read_text(encoding="utf-8", errors="replace"))
        app_sec = parsed.get("app", {}) if isinstance(parsed.get("app"), dict) else {}
        prog_sec = parsed.get("program", {}) if isinstance(parsed.get("program"), dict) else {}
        plat_sec = parsed.get("platforms", {}) if isinstance(parsed.get("platforms"), dict) else {}
        name = str(app_sec.get("name") or name)
        desc = str(app_sec.get("description") or "")
        primary_genre = str(app_sec.get("primary_genre") or primary_genre)
        genres = [str(g) for g in app_sec.get("genres", [])] if isinstance(app_sec.get("genres"), list) else []
        supported = [str(p) for p in plat_sec.get("supported", [])] if isinstance(plat_sec.get("supported"), list) else []
        kind = str(prog_sec.get("kind") or kind)

    meta = metadata.get(app_id, {}) if isinstance(metadata.get(app_id), dict) else {}
    if meta.get("primaryGenre"):
        primary_genre = str(meta["primaryGenre"])

    controls: List[str] = []
    seen = set()
    for rf in sorted(app_dir.rglob("*.roc"))[:4]:
        txt = rf.read_text(encoding="utf-8", errors="replace")
        for m in CMD_RE.finditer(txt):
            tok = m.group(1).upper()
            if tok not in seen:
                seen.add(tok)
                controls.append(tok)
                if len(controls) >= 5:
                    break
        if len(controls) >= 5:
            break
    if not controls:
        controls = ["START", "HELP", "RESET"]

    chips = [PLATFORM_SHORT[p] for p in supported if p in PLATFORM_SHORT][:6]
    if not chips and kind == "local-service":
        chips = ["LOCAL", "WEB"]

    return {
        "id": app_id,
        "name": name[:28],
        "desc": desc[:60],
        "genre": primary_genre.lower(),
        "genres": genres,
        "chips": chips,
        "controls": controls,
        "seed": _seed_int(app_id),
    }


def _draw_scene(
    draw: ImageDraw.ImageDraw,
    box: Tuple[int, int, int, int],
    genre: str,
    seed: int,
    frame: int,
    pal: Tuple[Tuple[int, int, int], Tuple[int, int, int], Tuple[int, int, int], Tuple[int, int, int]],
) -> None:
    x0, y0, x1, y1 = box
    w = x1 - x0
    h = y1 - h_zero if False else y1 - y0
    bg, panel, pri, acc = pal
    draw.rectangle([x0, y0, x1, y1], fill=(bg[0] // 2, bg[1] // 2, bg[2] // 2), outline=panel)

    s = seed
    def nxt(mod: int) -> int:
        nonlocal s
        s = (s * 1664525 + 1013904223) & 0xFFFFFFFF
        return s % mod

    if genre in ("arcade", "action", "platform", "beat-em-up", "fighting", "bullet-heaven", "survivors-like", "maze"):
        # Playfield grid + moving entities + player ship + score pulse
        for gx in range(x0 + 8, x1, max(12, w // 12)):
            draw.line([(gx, y0 + 2), (gx, y1 - 2)], fill=panel, width=1)
        px = x0 + int(w * (0.2 + 0.25 * frame)) % max(10, w - 16) + 8
        py = y1 - max(12, h // 6)
        draw.polygon([(px, py - 6), (px - 7, py + 5), (px + 7, py + 5)], fill=pri)
        for i in range(6):
            ex = x0 + 12 + (nxt(max(10, w - 24)) + frame * (6 + i * 2)) % max(10, w - 24)
            ey = y0 + 10 + (nxt(max(10, h // 2)) + frame * 4) % max(10, h // 2)
            r = max(3, min(7, w // 48))
            draw.ellipse([ex - r, ey - r, ex + r, ey + r], fill=acc if i % 2 == 0 else pri)
        draw.line([(px, py - 7), (px, y0 + 10 + (frame * 5) % max(8, h // 3))], fill=acc, width=2)

    elif genre in ("board", "tabletop", "strategy", "tactics", "puzzle", "logic"):
        cols, rows = 6, 4
        cw = max(6, (w - 16) // cols)
        ch = max(6, (h - 16) // rows)
        ox = x0 + (w - cols * cw) // 2
        oy = y0 + (h - rows * ch) // 2
        for r in range(rows):
            for c in range(cols):
                fill = panel if (r + c) % 2 == 0 else bg
                cx0, cy0 = ox + c * cw, oy + r * ch
                if (r * cols + c + frame) % 7 == 0:
                    fill = pri
                elif (r + c + frame * 2) % 9 == 0:
                    fill = acc
                draw.rectangle([cx0 + 1, cy0 + 1, cx0 + cw - 2, cy0 + ch - 2], fill=fill, outline=panel)

    elif genre in ("card", "deckbuilder", "dice", "push-your-luck"):
        cw = max(14, w // 6)
        ch = max(20, int(h * 0.56))
        base_x = x0 + (w - cw * 3) // 2
        base_y = y0 + (h - ch) // 2
        for i in range(3):
            lift = -4 if i == (frame % 3) else 0
            cx0 = base_x + i * (cw + 4) - 4
            cy0 = base_y + lift
            draw.rectangle([cx0, cy0, cx0 + cw, cy0 + ch], fill=pri if i != 1 else acc, outline=(240, 240, 245))
            draw.ellipse([cx0 + 4, cy0 + 5, cx0 + 10, cy0 + 11], fill=bg)
            draw.line([(cx0 + 4, cy0 + ch - 6), (cx0 + cw - 4, cy0 + ch - 6)], fill=bg, width=2)

    elif genre in ("roguelike", "dungeon-crawler", "rpg", "adventure", "indie", "mmorpg", "bbs-door"):
        # Dungeon rooms + corridor + player marker + loot
        rw, rh = w // 3, h // 2
        rooms = [
            (x0 + 10, y0 + 10, x0 + rw, y0 + rh),
            (x0 + w - rw - 10, y0 + 12, x0 + w - 10, y0 + rh + 6),
            (x0 + w // 3, y0 + h // 2 - 4, x0 + (2 * w) // 3, y0 + h - 10),
        ]
        draw.line([(rooms[0][2], rooms[0][1] + 10), (rooms[1][0], rooms[1][1] + 10)], fill=panel, width=4)
        draw.line([(rooms[1][0] + 12, rooms[1][3]), (rooms[2][2] - 8, rooms[2][1])], fill=panel, width=4)
        for rx0, ry0, rx1, ry1 in rooms:
            draw.rectangle([rx0, ry0, rx1, ry1], fill=bg, outline=pri, width=1)
        px = rooms[frame % 3][0] + 10
        py = rooms[frame % 3][1] + 10
        draw.ellipse([px - 4, py - 4, px + 4, py + 4], fill=acc)
        lx, ly = rooms[(frame + 1) % 3][2] - 10, rooms[(frame + 1) % 3][3] - 10
        draw.rectangle([lx - 3, ly - 3, lx + 3, ly + 3], fill=pri)

    elif genre in ("calculator", "economy"):
        # LCD display + keypad matrix
        lcd_h = max(14, h // 4)
        draw.rectangle([x0 + 10, y0 + 8, x1 - 10, y0 + 8 + lcd_h], fill=(24, 52, 42), outline=pri)
        bar_w = int((w - 30) * (0.4 + 0.2 * frame))
        draw.rectangle([x0 + 14, y0 + 12, x0 + 14 + bar_w, y0 + 8 + lcd_h - 4], fill=pri)
        cols, rows = 4, 3
        kw = max(8, (w - 32) // cols)
        kh = max(8, (h - lcd_h - 28) // rows)
        for r in range(rows):
            for c in range(cols):
                bx = x0 + 12 + c * (kw + 4)
                by = y0 + lcd_h + 14 + r * (kh + 4)
                active = (r * cols + c) == ((frame * 3 + seed % 5) % (cols * rows))
                draw.rectangle([bx, by, bx + kw, by + kh], fill=acc if active else panel)

    elif genre in ("music",):
        # Sequencer bars animated across frames
        bars = 10
        bw = max(4, (w - 20) // bars)
        for i in range(bars):
            level = ((nxt(70) + frame * 17 + i * 11) % 75) + 15
            bh = int((h - 20) * level / 100)
            bx = x0 + 10 + i * bw
            draw.rectangle([bx + 1, y1 - 10 - bh, bx + bw - 2, y1 - 10], fill=pri if i % 2 == 0 else acc)

    elif genre in ("productivity", "collaboration", "social", "utility", "everyday-tool"):
        # Structured semantic table / kanban rows
        row_h = max(8, (h - 24) // 5)
        draw.rectangle([x0 + 8, y0 + 8, x1 - 8, y0 + 8 + row_h], fill=pri)
        for r in range(1, 5):
            ry = y0 + 8 + r * (row_h + 2)
            if ry + row_h > y1 - 4:
                break
            hi = r == (frame % 4) + 1
            draw.rectangle([x0 + 8, ry, x1 - 8, ry + row_h], fill=acc if hi else panel)
            draw.rectangle([x0 + 12, ry + 3, x0 + w // 3, ry + row_h - 3], fill=bg)
            draw.rectangle([x0 + w // 3 + 6, ry + 3, x1 - 18, ry + row_h - 3], fill=bg)

    else:
        # Simulation / dev-tool / programming / terminal view
        line_h = max(6, (h - 20) // 6)
        for r in range(6):
            ly = y0 + 10 + r * line_h
            if ly + 4 > y1 - 4:
                break
            lw = int((w - 24) * (0.35 + ((nxt(55) + frame * 15) % 55) / 100))
            col = pri if r == 0 else (acc if r == (frame % 5) + 1 else panel)
            draw.rectangle([x0 + 12, ly, x0 + 12 + lw, ly + max(3, line_h - 3)], fill=col)


def _render_frame(spec: dict, size: Tuple[int, int], frame: int) -> Image.Image:
    w, h = size
    pal = GENRE_PALETTES.get(spec["genre"], DEFAULT_PALETTE)
    bg, panel, pri, acc = pal
    img = Image.new("RGB", (w, h), bg)
    draw = ImageDraw.Draw(img)
    font = ImageFont.load_default()

    # Outer bezel
    draw.rectangle([0, 0, w - 1, h - 1], outline=pri, width=2 if w >= 300 else 1)

    if w >= 300:
        # 320x200 full screenshot
        draw.rectangle([2, 2, w - 3, 24], fill=panel)
        draw.text((8, 7), spec["name"], fill=pri, font=font)
        draw.text((w - 92, 7), spec["genre"].upper()[:12], fill=acc, font=font)

        _draw_scene(draw, (8, 30, w - 8, h - 42), spec["genre"], spec["seed"], frame, pal)

        # Controls + platform chips footer
        draw.rectangle([2, h - 38, w - 3, h - 3], fill=panel)
        ctrl_line = "  ".join(f"[{c}]" for c in spec["controls"][:4])
        draw.text((8, h - 33), ctrl_line[:46], fill=(230, 238, 248), font=font)
        chip_line = " | ".join(spec["chips"][:6])
        draw.text((8, h - 18), chip_line[:46], fill=acc, font=font)
    else:
        # 160x100 demo frame
        draw.rectangle([1, 1, w - 2, 16], fill=panel)
        title = spec["name"][:18] if frame == 0 else f"{spec['name'][:13]} #{frame}"
        draw.text((4, 4), title, fill=pri if frame % 2 == 0 else acc, font=font)

        if frame == 0:
            # Attract-mode title card
            _draw_scene(draw, (6, 20, w - 6, h - 22), spec["genre"], spec["seed"], 0, pal)
            draw.rectangle([16, h // 2 - 14, w - 16, h // 2 + 12], fill=bg, outline=acc)
            draw.text((22, h // 2 - 7), spec["genre"].upper()[:16], fill=acc, font=font)
        else:
            _draw_scene(draw, (5, 20, w - 5, h - 18), spec["genre"], spec["seed"], frame, pal)

        footer = "PRESS START" if frame == 0 else f"DEMO {frame}/3  SCORE {frame * 150}"
        draw.rectangle([1, h - 15, w - 2, h - 2], fill=panel)
        draw.text((4, h - 12), footer[:24], fill=(225, 235, 245), font=font)

    # Quantize to compact 32-color indexed palette for deterministic tiny PNGs.
    return img.quantize(colors=32, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE)


def _png_bytes(img: Image.Image) -> bytes:
    buf = io.BytesIO()
    img.save(buf, format="PNG", optimize=True)
    return buf.getvalue()


def _gif_bytes(frames: List[Image.Image]) -> bytes:
    buf = io.BytesIO()
    rgb_frames = [f.convert("RGB").quantize(colors=32, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE) for f in frames]
    rgb_frames[0].save(
        buf,
        format="GIF",
        save_all=True,
        append_images=rgb_frames[1:],
        duration=DEMO_DURATION_MS,
        loop=0,
        optimize=True,
    )
    return buf.getvalue()


def generate_app_assets(spec: dict) -> Dict[str, bytes]:
    shot = _render_frame(spec, (SHOT_W, SHOT_H), frame=1)
    title_frame = _render_frame(spec, (DEMO_W, DEMO_H), frame=0)
    demo_frames = [_render_frame(spec, (DEMO_W, DEMO_H), frame=i) for i in range(1, FRAME_COUNT + 1)]
    out: Dict[str, bytes] = {
        f"screenshots/{spec['id']}.png": _png_bytes(shot),
        f"demos/{spec['id']}.gif": _gif_bytes([title_frame, *demo_frames]),
    }
    for idx, df in enumerate(demo_frames, 1):
        out[f"demos/{spec['id']}/frame-{idx:02d}.png"] = _png_bytes(df)
    return out


def _load_metadata(path: Path) -> Dict[str, dict]:
    if not path.is_file():
        return {}
    data = json.loads(path.read_text(encoding="utf-8", errors="replace"))
    return data if isinstance(data, dict) else {}


def main(argv: Sequence[str]) -> int:
    try:
        opts = parse_args(argv)
    except ValueError as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        print_usage()
        return 2

    if opts.show_help:
        print_usage()
        return 0

    if not opts.apps_dir.is_dir():
        print(f"ERROR: apps directory not found: {opts.apps_dir}", file=sys.stderr)
        return 2

    metadata = _load_metadata(DEFAULT_METADATA_PATH) if opts.apps_dir == DEFAULT_APPS_DIR else {}
    app_dirs = sorted(p for p in opts.apps_dir.iterdir() if p.is_dir() and not p.name.startswith("."))
    if opts.only_apps:
        wanted = set(opts.only_apps)
        app_dirs = [p for p in app_dirs if p.name in wanted]
        if not app_dirs:
            print(f"ERROR: no matching apps found for: {', '.join(sorted(wanted))}", file=sys.stderr)
            return 2
    if opts.limit is not None:
        app_dirs = app_dirs[: opts.limit]

    written = 0
    drifted: List[str] = []
    total_bytes = 0

    for app_dir in app_dirs:
        spec = _load_app_spec(app_dir, metadata)
        assets = generate_app_assets(spec)
        for rel, content in assets.items():
            target = opts.store_dir / rel
            total_bytes += len(content)
            if opts.mode == "write":
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(content)
                written += 1
            else:
                if not target.is_file() or target.read_bytes() != content:
                    drifted.append(rel)

    if opts.mode == "write":
        print(f"Wrote {written} media files for {len(app_dirs)} apps ({total_bytes / (1024 * 1024):.2f} MiB)")
        return 0

    if drifted:
        print(f"FAIL: {len(drifted)} media files missing or out of date (first 10: {', '.join(drifted[:10])})", file=sys.stderr)
        return 1
    print(f"OK: {len(app_dirs)} apps media verified ({total_bytes / (1024 * 1024):.2f} MiB)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
