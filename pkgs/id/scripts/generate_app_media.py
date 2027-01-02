#!/usr/bin/env python3
"""Real live-execution media renderer and encoder for all 388 ID apps.

Consumes real live-execution view captures produced by
`pkgs/id/scripts/capture_live_app_views.mjs` (`screen/1`, `semantic/1`,
`semantic/2`, `text/1`, `form/1`, `widget/1`, and headless Chrome `html-png`
captures) and renders/encodes authentic preview media assets for every app:
  - pkgs/id-explorer/store/screenshots/<app_id>.png (320x200 PNG)
  - pkgs/id-explorer/store/demos/<app_id>.gif (160x100 animated GIF, >= 4 frames)
  - pkgs/id-explorer/store/demos/<app_id>.mp4 (160x100 H.264 yuv420p MP4 via PyAV)
  - pkgs/id-explorer/store/demos/<app_id>/frame-01..03.png (160x100 PNGs)
  - pkgs/id-explorer/store/cabinet-icons/<app_id>-{32,64,128}.png (32/64/128 PNG tiers)

CLI argument contract (#3352):
  Usage: generate_app_media.py (--write | --check) [--apps-dir PATH] [--store-dir PATH]
         [--captures-dir PATH] [--app ID]... [--limit N] [--jobs N] [--help]
  - Boolean flags: --write, --check, -h, --help
  - Value options: --apps-dir, --store-dir, --captures-dir, --app (repeatable),
    --limit, --jobs (also --opt=value)
  - Exactly one of --write or --check is required.
  - Unknown flags, missing/invalid values, conflicting flags, duplicate
    single-value options, and stray positionals exit 2 before any file I/O.

Exit codes:
  0  --write succeeded, or --check verified all expected media assets on disk.
  1  --check detected missing, invalid, or corrupt media assets, or --write
     encountered missing/invalid live captures.
  2  Usage error or missing required input directory.
"""

from __future__ import annotations

import base64
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field
import io
import json
import os
from pathlib import Path
import re
import struct
import sys
import tempfile
import tomllib
from typing import Any, Dict, List, Optional, Sequence, Tuple

import av
from PIL import Image, ImageDraw, ImageFont

REPO_ROOT = Path(__file__).resolve().parents[3]
DEFAULT_APPS_DIR = REPO_ROOT / "pkgs" / "id" / "apps"
NOTES_WALL_DIR = REPO_ROOT / "pkgs" / "id" / "examples" / "tutorials" / "notes-wall"
DEFAULT_STORE_DIR = REPO_ROOT / "pkgs" / "id-explorer" / "store"
DEFAULT_CAPTURES_DIR = Path("/tmp/p6_live_captures")

CANVAS_W, CANVAS_H = 640, 400
SHOT_W, SHOT_H = 320, 200
DEMO_W, DEMO_H = 160, 100
ICON_TIERS = (32, 64, 128)
FRAME_COUNT = 3
DEMO_DURATION_MS = 650

# Exact xterm-256 palette matching pkgs/id/examples/roc-web-wasm/web/renderer.mjs
_BASIC_16 = (
    (17, 19, 24),
    (201, 74, 74),
    (78, 201, 123),
    (229, 192, 123),
    (97, 175, 239),
    (198, 120, 221),
    (86, 182, 194),
    (208, 215, 222),
    (110, 118, 129),
    (255, 107, 107),
    (105, 219, 124),
    (255, 212, 59),
    (116, 192, 252),
    (218, 119, 242),
    (102, 217, 232),
    (248, 250, 252),
)


def _build_xterm_palette() -> List[Optional[Tuple[int, int, int]]]:
    pal: List[Optional[Tuple[int, int, int]]] = [None] * 256
    for i in range(1, 16):
        pal[i] = _BASIC_16[i]
    for i in range(16, 232):
        v = i - 16
        r = 0 if (v // 36) == 0 else 55 + (v // 36) * 40
        g = 0 if ((v % 36) // 6) == 0 else 55 + ((v % 36) // 6) * 40
        b = 0 if (v % 6) == 0 else 55 + (v % 6) * 40
        pal[i] = (r, g, b)
    for i in range(232, 256):
        gray = 8 + (i - 232) * 10
        pal[i] = (gray, gray, gray)
    return pal


XTERM_PALETTE = _build_xterm_palette()

STYLE_TOKENS: Dict[str, Tuple[int, bool]] = {
    "emphasis": (15, True),
    "muted": (8, False),
    "heading": (11, True),
    "code": (14, False),
    "warning": (11, True),
    "success": (10, False),
    "link": (12, False),
}

_FONT_CACHE: Dict[Tuple[str, int], ImageFont.FreeTypeFont | ImageFont.ImageFont] = {}
_MONO_PATHS = (
    "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
    "/usr/share/fonts/truetype/freefont/FreeMono.ttf",
)
_MONO_BOLD_PATHS = (
    "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf",
    "/usr/share/fonts/truetype/freefont/FreeMonoBold.ttf",
)
_SANS_PATHS = (
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/truetype/freefont/FreeSans.ttf",
)
_SANS_BOLD_PATHS = (
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/truetype/freefont/FreeSansBold.ttf",
)


def _get_font(kind: str, size: int) -> ImageFont.FreeTypeFont | ImageFont.ImageFont:
    key = (kind, size)
    cached = _FONT_CACHE.get(key)
    if cached is not None:
        return cached
    paths = {
        "mono": _MONO_PATHS,
        "mono_bold": _MONO_BOLD_PATHS,
        "sans": _SANS_PATHS,
        "sans_bold": _SANS_BOLD_PATHS,
    }.get(kind, _MONO_PATHS)
    font: ImageFont.FreeTypeFont | ImageFont.ImageFont = ImageFont.load_default()
    for p in paths:
        if os.path.isfile(p):
            try:
                font = ImageFont.truetype(p, size=size)
                break
            except OSError:
                continue
    _FONT_CACHE[key] = font
    return font


@dataclass(frozen=True)
class CliOptions:
    mode: str
    apps_dir: Path
    store_dir: Path
    captures_dir: Path
    only_apps: Tuple[str, ...] = field(default_factory=tuple)
    limit: Optional[int] = None
    jobs: int = 4
    show_help: bool = False


def parse_args(argv: Sequence[str]) -> CliOptions:
    write_flag = False
    check_flag = False
    show_help = False
    apps_dir: Optional[Path] = None
    store_dir: Optional[Path] = None
    captures_dir: Optional[Path] = None
    only_apps: List[str] = []
    limit: Optional[int] = None
    jobs: Optional[int] = None

    def take_val(idx: int, opt: str) -> Tuple[str, int]:
        if idx + 1 >= len(argv) or not argv[idx + 1] or argv[idx + 1].startswith("-"):
            raise ValueError(f"Option '{opt}' requires a non-empty value")
        return argv[idx + 1], idx + 2

    def parse_pos_int(raw: str, opt: str) -> int:
        try:
            val = int(raw)
        except ValueError as exc:
            raise ValueError(f"Invalid {opt} value: {raw!r}") from exc
        if val < 1:
            raise ValueError(f"{opt} must be >= 1")
        return val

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
        elif arg == "--captures-dir":
            val, i = take_val(i, "--captures-dir")
            if captures_dir is not None:
                raise ValueError("Duplicate option '--captures-dir'")
            captures_dir = Path(val)
        elif arg.startswith("--captures-dir="):
            val = arg[len("--captures-dir=") :]
            if not val:
                raise ValueError("Option '--captures-dir=' requires a non-empty value")
            if captures_dir is not None:
                raise ValueError("Duplicate option '--captures-dir'")
            captures_dir = Path(val)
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
            limit = parse_pos_int(val, "--limit")
        elif arg.startswith("--limit="):
            val = arg[len("--limit=") :]
            if not val:
                raise ValueError("Option '--limit=' requires a non-empty value")
            if limit is not None:
                raise ValueError("Duplicate option '--limit'")
            limit = parse_pos_int(val, "--limit")
            i += 1
        elif arg == "--jobs":
            val, i = take_val(i, "--jobs")
            if jobs is not None:
                raise ValueError("Duplicate option '--jobs'")
            jobs = parse_pos_int(val, "--jobs")
        elif arg.startswith("--jobs="):
            val = arg[len("--jobs=") :]
            if not val:
                raise ValueError("Option '--jobs=' requires a non-empty value")
            if jobs is not None:
                raise ValueError("Duplicate option '--jobs'")
            jobs = parse_pos_int(val, "--jobs")
            i += 1
        elif arg.startswith("-"):
            raise ValueError(f"Unknown flag: {arg!r}")
        else:
            raise ValueError(f"Unexpected positional argument: {arg!r}")

    resolved_apps = apps_dir if apps_dir is not None else DEFAULT_APPS_DIR
    resolved_store = store_dir if store_dir is not None else DEFAULT_STORE_DIR
    resolved_captures = captures_dir if captures_dir is not None else DEFAULT_CAPTURES_DIR
    if show_help:
        return CliOptions(
            mode="help",
            apps_dir=resolved_apps,
            store_dir=resolved_store,
            captures_dir=resolved_captures,
            show_help=True,
        )
    if write_flag and check_flag:
        raise ValueError("Options '--write' and '--check' are mutually exclusive")
    if not write_flag and not check_flag:
        raise ValueError("Must specify exactly one of '--write' or '--check'")
    return CliOptions(
        mode="write" if write_flag else "check",
        apps_dir=resolved_apps,
        store_dir=resolved_store,
        captures_dir=resolved_captures,
        only_apps=tuple(only_apps),
        limit=limit,
        jobs=jobs if jobs is not None else 4,
        show_help=False,
    )


def print_usage() -> None:
    print(
        "Usage: generate_app_media.py (--write | --check) [--apps-dir PATH] [--store-dir PATH]\n"
        "                             [--captures-dir PATH] [--app ID]... [--limit N] [--jobs N] [--help]\n"
        "  --write               Render and encode real screenshots, GIFs, H.264 MP4s, frames, and 32/64/128 icons.\n"
        "  --check               Verify all media assets exist, decode cleanly, and have exact dimensions.\n"
        "  --apps-dir PATH       Override apps directory (default: pkgs/id/apps).\n"
        "  --store-dir PATH      Override store directory (default: pkgs/id-explorer/store).\n"
        "  --captures-dir PATH   Directory of live capture JSONs (default: /tmp/p6_live_captures).\n"
        "  --app ID              Generate/check only the specified app ID (repeatable).\n"
        "  --limit N             Limit to the first N apps (sorted).\n"
        "  --jobs N              Concurrent worker threads (default: 4).\n"
        "  -h, --help            Show this help message and exit 0.",
        file=sys.stderr,
    )


def _discover_app_dirs(apps_dir: Path) -> List[Path]:
    dirs = [p for p in apps_dir.iterdir() if p.is_dir() and not p.name.startswith(".")]
    if apps_dir.resolve() == DEFAULT_APPS_DIR.resolve() and NOTES_WALL_DIR.is_dir():
        dirs.append(NOTES_WALL_DIR)
    return sorted(dirs, key=lambda p: p.name)


def _load_app_title(app_dir: Path) -> str:
    toml_path = app_dir / "app.toml"
    if toml_path.is_file():
        try:
            parsed = tomllib.loads(toml_path.read_text(encoding="utf-8", errors="replace"))
            app_sec = parsed.get("app", {})
            if isinstance(app_sec, dict) and app_sec.get("name"):
                return str(app_sec["name"])
        except Exception:
            pass
    return app_dir.name.replace("-", " ").title()


def _clean_text(s: str) -> str:
    return "".join(ch if (ord(ch) >= 32 and ord(ch) != 127) else " " for ch in s)


def _xterm_rgb(idx: Any, default: Tuple[int, int, int]) -> Tuple[int, int, int]:
    if isinstance(idx, int) and 1 <= idx <= 255:
        c = XTERM_PALETTE[idx]
        if c is not None:
            return c
    return default


def _draw_header_bar(
    draw: ImageDraw.ImageDraw,
    title: str,
    scenario_label: str,
    surface_badge: str,
    accent: Tuple[int, int, int],
) -> int:
    header_h = 30
    draw.rectangle([0, 0, CANVAS_W - 1, header_h - 1], fill=(18, 26, 40))
    draw.line([(0, header_h - 1), (CANVAS_W - 1, header_h - 1)], fill=accent, width=2)
    font_title = _get_font("sans_bold", 15)
    font_meta = _get_font("mono", 12)
    draw.text((12, 6), _clean_text(title)[:34], fill=(242, 247, 255), font=font_title)
    badge = _clean_text(f"{scenario_label[:22]} · {surface_badge}")
    bbox = draw.textbbox((0, 0), badge, font=font_meta)
    bw = bbox[2] - bbox[0]
    draw.text((max(240, CANVAS_W - bw - 12), 8), badge, fill=accent, font=font_meta)
    return header_h


def _render_screen_view(
    parsed: Dict[str, Any],
    app_title: str,
    scenario_label: str,
) -> Image.Image:
    bg_default = (12, 16, 24)
    fg_default = (224, 232, 242)
    accent = (92, 226, 212)

    img = Image.new("RGB", (CANVAS_W, CANVAS_H), bg_default)
    draw = ImageDraw.Draw(img)
    top_y = _draw_header_bar(draw, app_title, scenario_label, "SCREEN", accent)

    rows = [str(r) for r in (parsed.get("rows") or [])]
    styles = parsed.get("styles") or []
    tokens = parsed.get("tokens") or []

    grid_h = max(len(rows), int(parsed.get("height") or 1), 1)
    grid_w = max(max((len(r) for r in rows), default=1), int(parsed.get("width") or 1), 1)

    avail_w = CANVAS_W - 16
    avail_h = CANVAS_H - top_y - 12

    # Choose monospace font size that fits the full terminal grid cleanly.
    cell_h = max(7, min(20, avail_h // grid_h))
    cell_w = max(5, min(12, avail_w // grid_w))
    font_size = max(8, min(18, int(min(cell_h * 0.92, cell_w * 1.62))))
    font_reg = _get_font("mono", font_size)
    font_bold = _get_font("mono_bold", font_size)

    # Measure actual glyph width to keep alignment tight.
    bbox = draw.textbbox((0, 0), "M", font=font_reg)
    gw = max(4, bbox[2] - bbox[0])
    step_x = min(cell_w, max(gw, avail_w // max(grid_w, 1)))
    step_y = min(cell_h, max(font_size + 1, avail_h // max(grid_h, 1)))

    total_w = step_x * grid_w
    total_h = step_y * grid_h
    ox = max(8, (CANVAS_W - total_w) // 2)
    oy = top_y + max(6, (avail_h - total_h) // 2)

    for r_idx, row_str in enumerate(rows):
        if oy + r_idx * step_y >= CANVAS_H - 4:
            break
        row_fg: List[Tuple[int, int, int]] = [fg_default] * max(len(row_str), grid_w)
        row_bg: List[Optional[Tuple[int, int, int]]] = [None] * max(len(row_str), grid_w)
        row_bold: List[bool] = [False] * max(len(row_str), grid_w)

        if r_idx < len(styles) and isinstance(styles[r_idx], list):
            for span in styles[r_idx]:
                if not isinstance(span, dict):
                    continue
                sx = int(span.get("x") or 0)
                slen = int(span.get("length") if span.get("length") is not None else (span.get("len") or 0))
                fg = _xterm_rgb(span.get("fg"), fg_default) if span.get("fg") else fg_default
                bg = _xterm_rgb(span.get("bg"), bg_default) if span.get("bg") else None
                bold = bool(span.get("bold"))
                for c in range(max(0, sx), min(len(row_fg), sx + max(0, slen))):
                    row_fg[c] = fg
                    if bg is not None:
                        row_bg[c] = bg
                    if bold:
                        row_bold[c] = True

        if r_idx < len(tokens) and isinstance(tokens[r_idx], list):
            for tok in tokens[r_idx]:
                if not isinstance(tok, dict):
                    continue
                sx = int(tok.get("x") or 0)
                slen = int(tok.get("length") if tok.get("length") is not None else (tok.get("len") or 0))
                tname = str(tok.get("token") or tok.get("style") or "")
                if tname in STYLE_TOKENS:
                    tfg_idx, tbold = STYLE_TOKENS[tname]
                    tfg = _xterm_rgb(tfg_idx, fg_default)
                    for c in range(max(0, sx), min(len(row_fg), sx + max(0, slen))):
                        row_fg[c] = tfg
                        if tbold:
                            row_bold[c] = True

        y = oy + r_idx * step_y
        # Draw background cells first in contiguous runs.
        c = 0
        row_len = len(row_str)
        while c < row_len:
            bg = row_bg[c]
            if bg is not None:
                c_end = c + 1
                while c_end < row_len and row_bg[c_end] == bg:
                    c_end += 1
                draw.rectangle(
                    [ox + c * step_x, y, ox + c_end * step_x, y + step_y],
                    fill=bg,
                )
                c = c_end
            else:
                c += 1

        # Draw characters.
        for c_idx, ch in enumerate(row_str):
            if ch == " ":
                continue
            code = ord(ch)
            if code < 32 or (127 <= code <= 159):
                continue
            x = ox + c_idx * step_x
            if x + step_x > CANVAS_W - 4:
                break
            draw.text(
                (x, y),
                ch,
                fill=row_fg[c_idx],
                font=font_bold if row_bold[c_idx] else font_reg,
            )

    draw.rectangle([0, 0, CANVAS_W - 1, CANVAS_H - 1], outline=(42, 62, 88), width=1)
    return img


def _collect_semantic_blocks(node: Any, out: List[Tuple[str, str]], depth: int = 0) -> None:
    if depth > 24 or len(out) >= 32 or not isinstance(node, dict):
        return
    kind = str(node.get("kind") or node.get("type") or "").lower()
    text = node.get("text")
    attrs = node.get("attrs") if isinstance(node.get("attrs"), dict) else {}
    children = node.get("children") if isinstance(node.get("children"), list) else []

    if kind == "heading" and isinstance(text, str) and text.strip():
        out.append(("heading", text.strip()))
    elif kind in ("code", "pre") and isinstance(text, str) and text.strip():
        for ln in text.splitlines()[:6]:
            out.append(("code", ln))
    elif kind == "kv":
        k = attrs.get("key") or attrs.get("label") or ""
        v = text or attrs.get("value") or ""
        if k or v:
            out.append(("kv", f"{k}: {v}".strip(": ")))
    elif kind == "stat":
        lbl = attrs.get("label") or ""
        val = text or attrs.get("value") or ""
        if lbl or val:
            out.append(("stat", f"{lbl}: {val}".strip(": ")))
    elif kind == "row":
        cells = []
        for ch in children:
            if isinstance(ch, dict):
                t = ch.get("text")
                if isinstance(t, str) and t.strip():
                    cells.append(t.strip())
                elif isinstance(ch.get("children"), list):
                    sub: List[Tuple[str, str]] = []
                    _collect_semantic_blocks(ch, sub, depth + 1)
                    if sub:
                        cells.append(" ".join(s[1] for s in sub))
        if cells:
            out.append(("row", "  |  ".join(cells)))
        return
    elif kind == "item":
        if isinstance(text, str) and text.strip():
            out.append(("item", f"• {text.strip()}"))
        else:
            sub = []
            for ch in children:
                _collect_semantic_blocks(ch, sub, depth + 1)
            if sub:
                out.append(("item", "• " + " ".join(s[1] for s in sub)))
            return
    elif isinstance(text, str) and text.strip():
        out.append((kind or "text", text.strip()))

    for ch in children:
        _collect_semantic_blocks(ch, out, depth + 1)


def _wrap_line(text: str, max_chars: int) -> List[str]:
    text = _clean_text(text)
    if len(text) <= max_chars:
        return [text]
    words = text.split(" ")
    lines: List[str] = []
    cur = ""
    for w in words:
        if not cur:
            cur = w[:max_chars]
        elif len(cur) + 1 + len(w) <= max_chars:
            cur += " " + w
        else:
            lines.append(cur)
            cur = w[:max_chars]
    if cur:
        lines.append(cur)
    return lines[:3]


def _render_semantic_view(
    parsed: Dict[str, Any],
    app_title: str,
    scenario_label: str,
    trailing_lines: Sequence[str] = (),
) -> Image.Image:
    bg = (14, 20, 32)
    panel = (22, 32, 50)
    accent = (122, 208, 255)
    highlight = (118, 240, 184)

    img = Image.new("RGB", (CANVAS_W, CANVAS_H), bg)
    draw = ImageDraw.Draw(img)
    title = str(parsed.get("title") or app_title)
    top_y = _draw_header_bar(draw, title, scenario_label, "UI", accent)

    blocks: List[Tuple[str, str]] = []
    _collect_semantic_blocks(parsed.get("root"), blocks)

    raw_actions = parsed.get("actions") if isinstance(parsed.get("actions"), list) else []
    actions: List[Dict[str, Any]] = [a for a in raw_actions if isinstance(a, dict)]

    if trailing_lines:
        existing_texts = [content.lower() for _, content in blocks]
        existing_action_keys = {
            str(a.get("id") or a.get("label") or a.get("action") or "").strip().lower()
            for a in actions
        }
        for tline in trailing_lines:
            cleaned = tline.strip()
            if not cleaned:
                continue
            is_buttons_line = cleaned.lower().startswith("buttons:") or (
                cleaned.startswith("[") and bool(re.fullmatch(r"(?:\[[^\[\]]+\]\s*)+", cleaned))
            )
            if is_buttons_line:
                for btn in re.findall(r"\[([^\[\]]+)\]", cleaned):
                    btn_clean = btn.strip()
                    if btn_clean and btn_clean.lower() not in existing_action_keys:
                        actions.append({"label": btn_clean})
                        existing_action_keys.add(btn_clean.lower())
            else:
                low = cleaned.lower()
                if not any(low in existing for existing in existing_texts):
                    blocks.append(("kv" if ":" in cleaned[:24] else "text", cleaned))
                    existing_texts.append(low)

    footer_h = 40 if actions else 10
    body_bottom = CANVAS_H - footer_h - 6

    draw.rounded_rectangle([12, top_y + 10, CANVAS_W - 12, body_bottom], radius=8, fill=panel, outline=(46, 68, 98), width=1)

    font_h = _get_font("sans_bold", 16)
    font_body = _get_font("sans", 13)
    font_mono = _get_font("mono", 12)
    font_chip = _get_font("mono_bold", 11)

    y = top_y + 20
    for kind, content in blocks:
        if y >= body_bottom - 16:
            break
        if kind == "heading":
            for ln in _wrap_line(content, 52):
                draw.text((24, y), ln, fill=highlight, font=font_h)
                y += 22
            draw.line([(24, y - 2), (CANVAS_W - 24, y - 2)], fill=(42, 62, 92), width=1)
            y += 4
        elif kind in ("code", "row"):
            for ln in _wrap_line(content, 72):
                if y >= body_bottom - 14:
                    break
                draw.rectangle([22, y - 1, CANVAS_W - 22, y + 15], fill=(16, 24, 38))
                draw.text((28, y), ln, fill=(140, 232, 244), font=font_mono)
                y += 17
        elif kind in ("kv", "stat"):
            for ln in _wrap_line(content, 64):
                if y >= body_bottom - 14:
                    break
                draw.text((24, y), ln, fill=(255, 214, 120), font=font_mono)
                y += 17
        elif kind == "item":
            for ln in _wrap_line(content, 68):
                if y >= body_bottom - 14:
                    break
                draw.text((28, y), ln, fill=(214, 226, 242), font=font_body)
                y += 18
        else:
            for ln in _wrap_line(content, 70):
                if y >= body_bottom - 14:
                    break
                draw.text((24, y), ln, fill=(228, 236, 248), font=font_body)
                y += 18

    if actions:
        ax = 12
        ay = CANVAS_H - footer_h + 4
        for act in actions[:5]:
            if not isinstance(act, dict):
                continue
            label = _clean_text(str(act.get("id") or act.get("label") or act.get("action") or ""))[:16]
            if not label:
                continue
            bbox = draw.textbbox((0, 0), label, font=font_chip)
            cw = (bbox[2] - bbox[0]) + 18
            if ax + cw > CANVAS_W - 12:
                break
            draw.rounded_rectangle([ax, ay, ax + cw, ay + 24], radius=5, fill=(32, 54, 82), outline=accent, width=1)
            draw.text((ax + 9, ay + 6), label, fill=(240, 248, 255), font=font_chip)
            ax += cw + 8

    draw.rectangle([0, 0, CANVAS_W - 1, CANVAS_H - 1], outline=(42, 62, 88), width=1)
    return img


def _render_form_or_widget_view(
    parsed: Dict[str, Any],
    app_title: str,
    scenario_label: str,
) -> Image.Image:
    kind = str(parsed.get("kind") or "form").upper()
    bg = (14, 20, 32)
    panel = (22, 32, 50)
    accent = (255, 198, 108)

    img = Image.new("RGB", (CANVAS_W, CANVAS_H), bg)
    draw = ImageDraw.Draw(img)
    title = str(parsed.get("title") or app_title)
    top_y = _draw_header_bar(draw, title, scenario_label, kind, accent)
    draw.rounded_rectangle([12, top_y + 10, CANVAS_W - 12, CANVAS_H - 12], radius=8, fill=panel, outline=(52, 72, 102), width=1)

    font_lbl = _get_font("sans_bold", 13)
    font_val = _get_font("mono", 12)
    y = top_y + 24
    items = parsed.get("fields") if isinstance(parsed.get("fields"), list) else (parsed.get("controls") or [])
    for item in items[:10]:
        if y > CANVAS_H - 36:
            break
        if isinstance(item, dict):
            lbl = _clean_text(str(item.get("label") or item.get("name") or item.get("id") or "Field"))[:28]
            val = _clean_text(str(item.get("value") or item.get("default") or item.get("kind") or ""))[:42]
            draw.text((24, y), lbl, fill=accent, font=font_lbl)
            draw.rectangle([240, y - 2, CANVAS_W - 24, y + 18], fill=(14, 22, 36), outline=(60, 82, 114))
            draw.text((248, y + 1), val, fill=(230, 240, 250), font=font_val)
            y += 28

    draw.rectangle([0, 0, CANVAS_W - 1, CANVAS_H - 1], outline=(42, 62, 88), width=1)
    return img


def _render_text_view(
    parsed: Dict[str, Any],
    app_title: str,
    scenario_label: str,
) -> Image.Image:
    bg = (11, 16, 20)
    accent = (116, 242, 168)

    img = Image.new("RGB", (CANVAS_W, CANVAS_H), bg)
    draw = ImageDraw.Draw(img)
    top_y = _draw_header_bar(draw, app_title, scenario_label, "DOS/TEXT", accent)

    raw_lines = parsed.get("lines")
    if isinstance(raw_lines, list) and raw_lines:
        lines = [str(x) for x in raw_lines]
    else:
        lines = str(parsed.get("text") or "").splitlines()
    if not lines:
        lines = [app_title]

    avail_h = CANVAS_H - top_y - 16
    avail_w = CANVAS_W - 24
    max_cols = max((len(l) for l in lines), default=40)
    max_rows = min(len(lines), 32)
    font_size = max(9, min(15, avail_h // max(max_rows, 1) - 2, int(avail_w / max(max_cols, 1) * 1.6)))
    font_reg = _get_font("mono", font_size)
    font_bold = _get_font("mono_bold", font_size)
    step_y = max(font_size + 3, min(20, avail_h // max(max_rows, 1)))

    y = top_y + 10
    for idx, line in enumerate(lines[:32]):
        if y + step_y > CANVAS_H - 6:
            break
        cleaned = _clean_text(line)[:96]
        color = accent if idx == 0 else ((255, 214, 118) if ":" in cleaned[:24] else (216, 232, 224))
        draw.text((12, y), cleaned, fill=color, font=font_bold if idx == 0 else font_reg)
        y += step_y

    draw.rectangle([0, 0, CANVAS_W - 1, CANVAS_H - 1], outline=(38, 68, 56), width=1)
    return img


def _extract_embedded_view(parsed: Dict[str, Any]) -> Tuple[Optional[Dict[str, Any]], List[str]]:
    """Detect a text frame whose first non-empty line is a JSON view object (semantic/screen/form/widget)."""
    raw_lines = parsed.get("lines")
    if isinstance(raw_lines, list) and raw_lines:
        lines = [str(x) for x in raw_lines]
    else:
        lines = str(parsed.get("text") or "").splitlines()

    first_idx: Optional[int] = None
    first_line = ""
    for idx, ln in enumerate(lines):
        stripped = ln.strip()
        if stripped:
            first_idx = idx
            first_line = stripped
            break

    if first_idx is None or not first_line.startswith("{"):
        return None, []

    try:
        obj = json.loads(first_line)
    except (ValueError, TypeError):
        return None, []

    if not isinstance(obj, dict) or obj.get("kind") not in ("semantic", "screen", "form", "widget"):
        return None, []

    trailing = [ln.strip() for ln in lines[first_idx + 1 :] if ln.strip()]
    return obj, trailing


def render_captured_frame(frame: Dict[str, Any], app_title: str) -> Image.Image:
    """Render one real live-captured frame into a 640x400 RGB PIL Image."""
    if isinstance(frame.get("png_base64"), str) and frame["png_base64"]:
        raw = base64.b64decode(frame["png_base64"])
        with Image.open(io.BytesIO(raw)) as im:
            rgb = im.convert("RGB")
            if rgb.size != (CANVAS_W, CANVAS_H):
                rgb = rgb.resize((CANVAS_W, CANVAS_H), Image.Resampling.LANCZOS)
            return rgb

    parsed = frame.get("parsed") if isinstance(frame.get("parsed"), dict) else {"kind": "text", "text": app_title}
    label = str(frame.get("label") or "Live")
    kind = str(parsed.get("kind") or "text")

    if kind == "text":
        embedded, trailing = _extract_embedded_view(parsed)
        if embedded is not None:
            ekind = str(embedded.get("kind"))
            if ekind == "semantic":
                return _render_semantic_view(embedded, app_title, label, trailing_lines=trailing)
            if ekind == "screen":
                return _render_screen_view(embedded, app_title, label)
            if ekind in ("form", "widget"):
                return _render_form_or_widget_view(embedded, app_title, label)

    if kind == "screen":
        return _render_screen_view(parsed, app_title, label)
    if kind == "semantic":
        return _render_semantic_view(parsed, app_title, label)
    if kind in ("form", "widget"):
        return _render_form_or_widget_view(parsed, app_title, label)
    return _render_text_view(parsed, app_title, label)


def _png_bytes(img: Image.Image, colors: int = 64) -> bytes:
    buf = io.BytesIO()
    q = img.convert("RGB").quantize(colors=colors, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE)
    q.save(buf, format="PNG", optimize=True)
    return buf.getvalue()


def _gif_bytes(frames: List[Image.Image]) -> bytes:
    buf = io.BytesIO()
    q_frames = [
        f.convert("RGB").quantize(colors=48, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE)
        for f in frames
    ]
    q_frames[0].save(
        buf,
        format="GIF",
        save_all=True,
        append_images=q_frames[1:],
        duration=DEMO_DURATION_MS,
        loop=0,
        optimize=True,
    )
    return buf.getvalue()


def _mp4_top_level_atoms(data: bytes) -> List[str]:
    """Parse ISO BMFF top-level atom types in order."""
    atoms: List[str] = []
    pos = 0
    total = len(data)
    while pos + 8 <= total:
        size, raw_type = struct.unpack(">I4s", data[pos : pos + 8])
        if size == 1:
            if pos + 16 > total:
                break
            size = struct.unpack(">Q", data[pos + 8 : pos + 16])[0]
            if size < 16:
                break
        elif size == 0:
            size = total - pos
        elif size < 8:
            break
        if pos + size > total:
            break
        atoms.append(raw_type.decode("ascii", "replace"))
        pos += size
    return atoms


def _mp4_bytes(frames: List[Image.Image]) -> bytes:
    """Encode a real H.264 yuv420p +faststart MP4 via PyAV from live-captured demo frames."""
    tmp_path: Optional[str] = None
    try:
        with tempfile.NamedTemporaryFile(suffix=".mp4", delete=False) as tf:
            tmp_path = tf.name
        with av.open(tmp_path, mode="w", format="mp4", options={"movflags": "+faststart"}) as container:
            stream = container.add_stream("libx264", rate=2)
            stream.width = DEMO_W
            stream.height = DEMO_H
            stream.pix_fmt = "yuv420p"
            stream.options = {"crf": "28", "preset": "ultrafast"}

            # Repeat each scenario frame twice at 2fps (1.0s per scenario, >= 8 frames total).
            for pil_img in frames:
                rgb = pil_img.convert("RGB")
                if rgb.size != (DEMO_W, DEMO_H):
                    rgb = rgb.resize((DEMO_W, DEMO_H), Image.Resampling.LANCZOS)
                vf = av.VideoFrame.from_image(rgb)
                for _ in range(2):
                    for pkt in stream.encode(vf):
                        container.mux(pkt)
            for pkt in stream.encode():
                container.mux(pkt)
        return Path(tmp_path).read_bytes()
    finally:
        if tmp_path is not None:
            try:
                os.unlink(tmp_path)
            except OSError:
                pass


def _make_icon_tier(canvas_img: Image.Image, size: int) -> Image.Image:
    """Create an exact (size, size) square cabinet icon tier from the live-running view."""
    # Center-fit the 16:10 live view onto a dark cabinet square with crisp bezel,
    # keeping full readability without squashing aspect ratio.
    sq = Image.new("RGB", (size, size), (14, 20, 32))
    target_w = max(4, size - 2)
    target_h = max(4, int(round(target_w * (CANVAS_H / CANVAS_W))))
    if target_h > size - 2:
        target_h = size - 2
        target_w = max(4, int(round(target_h * (CANVAS_W / CANVAS_H))))
    resized = canvas_img.resize((target_w, target_h), Image.Resampling.LANCZOS)
    ox = (size - target_w) // 2
    oy = (size - target_h) // 2
    sq.paste(resized, (ox, oy))
    draw = ImageDraw.Draw(sq)
    draw.rectangle([0, 0, size - 1, size - 1], outline=(76, 124, 168), width=1)
    return sq


def generate_app_assets_from_capture(app_id: str, app_title: str, capture: Dict[str, Any]) -> Dict[str, bytes]:
    frames_data = capture.get("frames")
    if not isinstance(frames_data, list) or len(frames_data) < 4:
        raise ValueError(f"{app_id}: capture must contain >= 4 live frames (got {len(frames_data) if isinstance(frames_data, list) else 0})")

    canvases = [render_captured_frame(f, app_title) for f in frames_data[:4]]

    # Primary screenshot: 320x200 crisp view of the live app (prefer active frame 1 if distinct, else frame 0).
    primary_canvas = canvases[1] if len(canvases) > 1 else canvases[0]
    shot_img = primary_canvas.resize((SHOT_W, SHOT_H), Image.Resampling.LANCZOS)

    demo_imgs = [c.resize((DEMO_W, DEMO_H), Image.Resampling.LANCZOS) for c in canvases]

    out: Dict[str, bytes] = {
        f"screenshots/{app_id}.png": _png_bytes(shot_img, colors=64),
        f"demos/{app_id}.gif": _gif_bytes(demo_imgs),
        f"demos/{app_id}.mp4": _mp4_bytes(demo_imgs),
    }
    for idx in range(1, FRAME_COUNT + 1):
        out[f"demos/{app_id}/frame-{idx:02d}.png"] = _png_bytes(demo_imgs[idx], colors=64)
    for tier in ICON_TIERS:
        icon_img = _make_icon_tier(primary_canvas, tier)
        out[f"cabinet-icons/{app_id}-{tier}.png"] = _png_bytes(icon_img, colors=64)
    return out


def _write_atomic(target: Path, data: bytes) -> None:
    target.parent.mkdir(parents=True, exist_ok=True)
    tmp = target.with_name(f"{target.name}.tmp.{os.getpid()}")
    tmp.write_bytes(data)
    os.replace(tmp, target)


def _check_one_app(app_id: str, store_dir: Path) -> Tuple[List[str], int]:
    errors: List[str] = []
    total_bytes = 0

    shot_path = store_dir / "screenshots" / f"{app_id}.png"
    if not shot_path.is_file() or shot_path.stat().st_size == 0:
        errors.append(f"{app_id}: missing screenshot {shot_path}")
    else:
        total_bytes += shot_path.stat().st_size
        try:
            with Image.open(shot_path) as im:
                if im.format != "PNG" or im.size != (SHOT_W, SHOT_H):
                    errors.append(f"{app_id}: bad screenshot {im.format} {im.size}")
                elif im.convert("RGB").getextrema() == ((0, 0), (0, 0), (0, 0)):
                    errors.append(f"{app_id}: blank black screenshot")
        except Exception as exc:
            errors.append(f"{app_id}: corrupt screenshot ({exc})")

    gif_path = store_dir / "demos" / f"{app_id}.gif"
    if not gif_path.is_file() or gif_path.stat().st_size == 0:
        errors.append(f"{app_id}: missing demo GIF {gif_path}")
    else:
        total_bytes += gif_path.stat().st_size
        try:
            with Image.open(gif_path) as im:
                n_frames = getattr(im, "n_frames", 1)
                if im.format != "GIF" or im.size != (DEMO_W, DEMO_H) or n_frames < 4:
                    errors.append(f"{app_id}: bad demo GIF fmt={im.format} size={im.size} frames={n_frames}")
        except Exception as exc:
            errors.append(f"{app_id}: corrupt demo GIF ({exc})")

    mp4_path = store_dir / "demos" / f"{app_id}.mp4"
    if not mp4_path.is_file() or mp4_path.stat().st_size == 0:
        errors.append(f"{app_id}: missing demo MP4 {mp4_path}")
    else:
        total_bytes += mp4_path.stat().st_size
        try:
            mp4_data = mp4_path.read_bytes()
            atoms = _mp4_top_level_atoms(mp4_data)
            if "moov" not in atoms or "mdat" not in atoms or atoms.index("moov") >= atoms.index("mdat"):
                errors.append(f"{app_id}: MP4 missing +faststart (moov must precede mdat, atoms={atoms})")
            with av.open(str(mp4_path)) as container:
                vstreams = [s for s in container.streams if s.type == "video"]
                if not vstreams:
                    errors.append(f"{app_id}: MP4 has no video stream")
                else:
                    vs = vstreams[0]
                    if vs.codec_context.name != "h264":
                        errors.append(f"{app_id}: MP4 codec is {vs.codec_context.name}, expected h264")
                    if vs.codec_context.pix_fmt != "yuv420p":
                        errors.append(f"{app_id}: MP4 pix_fmt is {vs.codec_context.pix_fmt}, expected yuv420p")
                    if (vs.width, vs.height) != (DEMO_W, DEMO_H):
                        errors.append(f"{app_id}: MP4 size is {(vs.width, vs.height)}, expected {(DEMO_W, DEMO_H)}")
                    decoded = 0
                    for _ in container.decode(video=0):
                        decoded += 1
                    if decoded < 4:
                        errors.append(f"{app_id}: MP4 decoded only {decoded} frames (< 4)")
        except Exception as exc:
            errors.append(f"{app_id}: corrupt demo MP4 ({exc})")

    for idx in range(1, FRAME_COUNT + 1):
        fp = store_dir / "demos" / app_id / f"frame-{idx:02d}.png"
        if not fp.is_file() or fp.stat().st_size == 0:
            errors.append(f"{app_id}: missing demo frame {fp}")
        else:
            total_bytes += fp.stat().st_size
            try:
                with Image.open(fp) as im:
                    if im.format != "PNG" or im.size != (DEMO_W, DEMO_H):
                        errors.append(f"{app_id}: bad frame-{idx:02d} {im.format} {im.size}")
            except Exception as exc:
                errors.append(f"{app_id}: corrupt frame-{idx:02d} ({exc})")

    for tier in ICON_TIERS:
        ip = store_dir / "cabinet-icons" / f"{app_id}-{tier}.png"
        if not ip.is_file() or ip.stat().st_size == 0:
            errors.append(f"{app_id}: missing icon tier {ip}")
        else:
            total_bytes += ip.stat().st_size
            try:
                with Image.open(ip) as im:
                    if im.format != "PNG" or im.size != (tier, tier):
                        errors.append(f"{app_id}: bad icon tier-{tier} {im.format} {im.size}")
            except Exception as exc:
                errors.append(f"{app_id}: corrupt icon tier-{tier} ({exc})")

    return errors, total_bytes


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

    app_dirs = _discover_app_dirs(opts.apps_dir)
    if opts.only_apps:
        known = {p.name for p in app_dirs}
        unknown = sorted({aid for aid in opts.only_apps if aid not in known})
        if unknown:
            print(f"ERROR: unknown --app ID(s): {', '.join(unknown)}", file=sys.stderr)
            return 2
        wanted = set(opts.only_apps)
        app_dirs = [p for p in app_dirs if p.name in wanted]
    if opts.limit is not None:
        app_dirs = app_dirs[: opts.limit]

    if opts.mode == "check":
        all_errors: List[str] = []
        total_bytes = 0
        with ThreadPoolExecutor(max_workers=opts.jobs) as pool:
            for errs, nbytes in pool.map(lambda d: _check_one_app(d.name, opts.store_dir), app_dirs):
                all_errors.extend(errs)
                total_bytes += nbytes
        if all_errors:
            print(
                f"FAIL: {len(all_errors)} media check error(s) across {len(app_dirs)} apps "
                f"(first 15: {'; '.join(all_errors[:15])})",
                file=sys.stderr,
            )
            return 1
        print(f"OK: {len(app_dirs)} apps media verified (PNG/GIF/H.264-MP4/frames/32-64-128 tiers, {total_bytes / (1024 * 1024):.2f} MiB)")
        return 0

    # --write mode
    if not opts.captures_dir.is_dir():
        print(f"ERROR: captures directory not found: {opts.captures_dir}", file=sys.stderr)
        return 1

    def write_one(app_dir: Path) -> Tuple[Optional[str], int, int]:
        app_id = app_dir.name
        cap_path = opts.captures_dir / f"{app_id}.json"
        if not cap_path.is_file():
            return f"{app_id}: missing live capture {cap_path}", 0, 0
        try:
            capture = json.loads(cap_path.read_text(encoding="utf-8"))
            title = _load_app_title(app_dir)
            assets = generate_app_assets_from_capture(app_id, title, capture)
            nbytes = 0
            for rel, content in assets.items():
                _write_atomic(opts.store_dir / rel, content)
                nbytes += len(content)
            return None, len(assets), nbytes
        except Exception as exc:
            return f"{app_id}: {exc}", 0, 0

    errors: List[str] = []
    written = 0
    total_bytes = 0
    with ThreadPoolExecutor(max_workers=opts.jobs) as pool:
        for err, count, nbytes in pool.map(write_one, app_dirs):
            if err:
                errors.append(err)
            else:
                written += count
                total_bytes += nbytes

    if errors:
        print(
            f"FAIL: {len(errors)} app(s) failed media generation (first 15: {'; '.join(errors[:15])})",
            file=sys.stderr,
        )
        return 1
    print(f"Wrote {written} media files for {len(app_dirs)} apps ({total_bytes / (1024 * 1024):.2f} MiB)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
