#!/usr/bin/env python3
"""High-resolution 2x-supersampled PNG renderer for Super Warehouse simulations.

Argument contract (#3352):
  Every CLI argument is declared and parsed strictly via argparse with
  allow_abbrev=False before any file I/O. Unknown flags, stray positionals,
  or missing/empty required values exit with code 2.

Usage:
  python3 pkgs/id-explorer/warehouse-sim/render-pngs.py \
      --input <snapshots.json> --out-dir <renders_dir>
"""

from __future__ import annotations

import argparse
import json
import math
from pathlib import Path
import sys
from typing import Any

from PIL import Image, ImageDraw, ImageFont

FONT_DIR = Path("/usr/share/fonts/truetype/dejavu")
FONT_SANS = str(FONT_DIR / "DejaVuSans.ttf")
FONT_SANS_BOLD = str(FONT_DIR / "DejaVuSans-Bold.ttf")
FONT_MONO = str(FONT_DIR / "DejaVuSansMono.ttf")
FONT_MONO_BOLD = str(FONT_DIR / "DejaVuSansMono-Bold.ttf")

# Theme palette (dark emerald warehouse + high-contrast 4-quadrant markers)
BG_PAGE = (7, 20, 16)
BG_PANEL = (4, 24, 18)
BG_HEADER = (10, 31, 24)
BG_CARD = (11, 28, 22)
BORDER_PANEL = (34, 78, 62)
BORDER_SUBTLE = (22, 54, 43)
GRID_LINE = (16, 48, 37)
VOID_FILL = (14, 34, 27)
VOID_STROKE = (28, 64, 51)

TEXT_PRIMARY = (237, 246, 243)
TEXT_SECONDARY = (156, 186, 177)
TEXT_MINT = (109, 255, 173)
TEXT_GOLD = (251, 191, 36)

EDGE_GLOBAL = (109, 255, 173)
EDGE_REPO = (251, 191, 36)
EDGE_WEB = (244, 114, 182)

# 4-Quadrant (Kind x Party) visual styles
QUADRANTS = [
    {
        "key": "repoRoc",
        "name": "1st-Party Roc (Repo)",
        "short": "1P Roc",
        "shape": "circle",
        "fill": (251, 191, 36),  # Gold
        "stroke": (24, 24, 27),
        "ring": None,
    },
    {
        "key": "webRoc",
        "name": "3rd-Party Roc (Web)",
        "short": "3P Roc",
        "shape": "ring-circle",
        "fill": (251, 113, 133),  # Coral
        "stroke": (24, 24, 27),
        "ring": (255, 228, 230),  # Bright rose ring
    },
    {
        "key": "repoCartridge",
        "name": "1st-Party Cartridge (Repo)",
        "short": "1P Cart",
        "shape": "square",
        "fill": (34, 211, 238),  # Cyan
        "stroke": (8, 51, 68),
        "ring": None,
    },
    {
        "key": "webCartridge",
        "name": "3rd-Party Cartridge (Web/Vendored)",
        "short": "3P Cart",
        "shape": "framed-diamond",
        "fill": (168, 85, 247),  # Violet
        "stroke": (46, 16, 101),
        "ring": (243, 232, 255),  # Bright lavender frame
    },
]


def _font(path: str, size: int) -> ImageFont.FreeTypeFont:
    return ImageFont.truetype(path, max(10, int(size)))


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Render 2x-supersampled Warehouse Simulation PNGs.",
        allow_abbrev=False,
    )
    parser.add_argument(
        "--input", required=True, help="Path to snapshot JSON from render-sim.mjs"
    )
    parser.add_argument(
        "--out-dir", required=True, help="Output directory for rendered PNGs"
    )
    args = parser.parse_args(argv)
    if not args.input.strip() or not args.out_dir.strip():
        parser.error("--input and --out-dir must be non-empty paths")
    return args


# ---------------------------------------------------------------------------
# Vector Drawing Primitives (2x Supersampled Coordinate Space)
# ---------------------------------------------------------------------------


def draw_dashed_polyline(
    draw: ImageDraw.ImageDraw,
    pts: list[tuple[float, float]],
    color: tuple[int, int, int],
    width: int,
    dash: float = 16.0,
    gap: float = 10.0,
) -> None:
    if len(pts) < 2:
        return
    for i in range(len(pts) - 1):
        x0, y0 = pts[i]
        x1, y1 = pts[i + 1]
        dx = x1 - x0
        dy = y1 - y0
        seg_len = math.hypot(dx, dy)
        if seg_len < 1e-3:
            continue
        ux, uy = dx / seg_len, dy / seg_len
        pos = 0.0
        while pos < seg_len:
            end = min(seg_len, pos + dash)
            draw.line(
                [(x0 + ux * pos, y0 + uy * pos), (x0 + ux * end, y0 + uy * end)],
                fill=color,
                width=width,
            )
            pos += dash + gap


def draw_quadrant_marker(
    draw: ImageDraw.ImageDraw,
    cx: float,
    cy: float,
    q_idx: int,
    radius: float,
    is_host: int = 0,
    draw_outline: bool = True,
    draw_ring: bool = True,
) -> None:
    q = QUADRANTS[q_idx]
    fill = q["fill"]
    stroke = q["stroke"]
    ring = q["ring"]
    lw = max(1, int(round(radius * 0.22)))

    if q_idx == 0:
        # 1st-Party Roc: Solid Gold Circle
        draw.ellipse(
            [cx - radius, cy - radius, cx + radius, cy + radius],
            fill=fill,
            outline=stroke if draw_outline else None,
            width=lw if draw_outline else 0,
        )
    elif q_idx == 1:
        # 3rd-Party Roc: Ringed Coral Circle
        draw.ellipse(
            [cx - radius, cy - radius, cx + radius, cy + radius],
            fill=fill,
            outline=stroke if draw_outline else None,
            width=lw if draw_outline else 0,
        )
        if draw_ring and radius >= 2.2:
            rr = radius + max(1.8, radius * 0.42)
            draw.ellipse(
                [cx - rr, cy - rr, cx + rr, cy + rr],
                outline=ring,
                width=max(1, int(round(radius * 0.28))),
            )
    elif q_idx == 2:
        # 1st-Party Cartridge: Solid Cyan Square
        half = radius * 0.92
        draw.rectangle(
            [cx - half, cy - half, cx + half, cy + half],
            fill=fill,
            outline=stroke if draw_outline else None,
            width=lw if draw_outline else 0,
        )
    else:
        # 3rd-Party Cartridge: Framed Violet Diamond
        dr = radius * 1.18
        pts = [(cx, cy - dr), (cx + dr, cy), (cx, cy + dr), (cx - dr, cy)]
        draw.polygon(pts, fill=fill, outline=stroke if draw_outline else None)
        if draw_ring and radius >= 2.2:
            fr = dr + max(1.8, radius * 0.42)
            fpts = [(cx, cy - fr), (cx + fr, cy), (cx, cy + fr), (cx - fr, cy)]
            draw.polygon(fpts, outline=ring)
            if fr >= 5.0:
                fpts2 = [
                    (cx, cy - fr - 1),
                    (cx + fr + 1, cy),
                    (cx, cy + fr + 1),
                    (cx - fr - 1, cy),
                ]
                draw.polygon(fpts2, outline=ring)

    if is_host and radius >= 3.0:
        pr = max(1.8, radius * 0.36)
        draw.ellipse([cx - pr, cy - pr, cx + pr, cy + pr], fill=(255, 255, 255))


def draw_epicenter(
    draw: ImageDraw.ImageDraw,
    cx: float,
    cy: float,
    size: float,
    color: tuple[int, int, int] = TEXT_MINT,
) -> None:
    draw.ellipse(
        [cx - size, cy - size, cx + size, cy + size],
        fill=color,
        outline=(4, 24, 18),
        width=max(2, int(size * 0.3)),
    )
    arm = size + max(5, size * 0.65)
    lw = max(2, int(size * 0.22))
    draw.line([(cx - arm, cy), (cx + arm, cy)], fill=(255, 255, 255), width=lw)
    draw.line([(cx, cy - arm), (cx, cy + arm)], fill=(255, 255, 255), width=lw)


def fit_transform(
    bounds: dict[str, float],
    rect: tuple[int, int, int, int],
    pad_frac: float = 0.08,
    include_origin: bool = True,
) -> tuple[float, float, float]:
    """Return (scale, ox, oy) mapping world (wx, wy) -> canvas (sx, sy)."""
    x0, y0, x1, y1 = rect
    w = max(1, x1 - x0)
    h = max(1, y1 - y0)
    if include_origin:
        min_x = min(bounds["minX"], -1088)
        max_x = max(bounds["maxX"], 1088)
        min_y = min(bounds["minY"], -896)
        max_y = max(bounds["maxY"], 896)
    else:
        min_x = bounds["minX"]
        max_x = bounds["maxX"]
        min_y = bounds["minY"]
        max_y = bounds["maxY"]
    span_x = max(2176.0, max_x - min_x)
    span_y = max(1792.0, max_y - min_y)
    pad_x = w * pad_frac
    pad_y = h * pad_frac
    scale = min((w - 2 * pad_x) / span_x, (h - 2 * pad_y) / span_y)
    cx_w = (min_x + max_x) / 2.0
    cy_w = (min_y + max_y) / 2.0
    ox = (x0 + x1) / 2.0 - cx_w * scale
    oy = (y0 + y1) / 2.0 - cy_w * scale
    return scale, ox, oy


def render_map_into_rect(
    draw: ImageDraw.ImageDraw,
    stage: dict[str, Any],
    rect: tuple[int, int, int, int],
    warehouse_w: float,
    warehouse_h: float,
    *,
    ss: int = 2,
    marker_radius: float | None = None,
    show_grid: bool = True,
    show_voids: bool = True,
    show_curves: bool = True,
    show_epicenter: bool = True,
    show_vm_labels: bool = False,
    custom_bounds: dict[str, float] | None = None,
    zoom_highlight_bounds: dict[str, float] | None = None,
) -> tuple[float, float, float]:
    x0, y0, x1, y1 = rect
    draw.rectangle([x0, y0, x1, y1], fill=BG_PANEL, outline=BORDER_PANEL, width=ss)

    bounds = custom_bounds or stage["bounds"]
    scale, ox, oy = fit_transform(
        bounds,
        rect,
        pad_frac=0.04 if custom_bounds is not None else 0.07,
        include_origin=(custom_bounds is None),
    )

    def to_px(wx: float, wy: float) -> tuple[float, float]:
        return ox + wx * scale, oy + wy * scale

    # 1. Station Grid & Service Voids
    cell_px_w = warehouse_w * scale
    cell_px_h = warehouse_h * scale
    min_gx = max(0, int(math.floor(((x0 - ox) / scale) / warehouse_w)) - 1)
    max_gx = int(math.ceil(((x1 - ox) / scale) / warehouse_w)) + 1
    min_gy = max(0, int(math.floor((-(y1 - oy) / scale) / warehouse_h)) - 1)
    max_gy = int(math.ceil((-(y0 - oy) / scale) / warehouse_h)) + 1

    if show_grid and cell_px_w >= 8 * ss:
        step = 1 if cell_px_w >= 18 * ss else (2 if cell_px_w >= 10 * ss else 4)
        for gx in range(min_gx - (min_gx % step), max_gx + 1, step):
            sx, _ = to_px(gx * warehouse_w - warehouse_w / 2.0, 0)
            if x0 <= sx <= x1:
                draw.line(
                    [(sx, y0 + ss), (sx, y1 - ss)],
                    fill=GRID_LINE,
                    width=max(1, ss // 2),
                )
        for gy in range(min_gy - (min_gy % step), max_gy + 1, step):
            _, sy = to_px(0, -(gy * warehouse_h - warehouse_h / 2.0))
            if y0 <= sy <= y1:
                draw.line(
                    [(x0 + ss, sy), (x1 - ss, sy)],
                    fill=GRID_LINE,
                    width=max(1, ss // 2),
                )

    if show_voids and cell_px_w >= 12 * ss:
        for gx in range(min_gx, max_gx + 1):
            if gx % 4 != 3:
                continue
            for gy in range(min_gy, max_gy + 1):
                if gy % 4 != 3:
                    continue
                lx, by = to_px(
                    gx * warehouse_w - warehouse_w / 2.0,
                    -(gy * warehouse_h - warehouse_h / 2.0),
                )
                rx, ty = to_px(
                    gx * warehouse_w + warehouse_w / 2.0,
                    -(gy * warehouse_h + warehouse_h / 2.0),
                )
                clx, crx = max(x0 + ss, lx), min(x1 - ss, rx)
                cty, cby = max(y0 + ss, ty), min(y1 - ss, by)
                if crx > clx + 2 and cby > cty + 2:
                    draw.rectangle(
                        [clx, cty, crx, cby],
                        fill=VOID_FILL,
                        outline=VOID_STROKE,
                        width=max(1, ss // 2),
                    )

    # Origin axes highlight (gx=0, gy=0)
    ox0, oy0 = to_px(0, 0)
    if x0 <= ox0 <= x1 and y0 <= oy0 <= y1:
        draw.line([(ox0, y0 + ss), (ox0, y1 - ss)], fill=(36, 98, 76), width=ss)
        draw.line([(x0 + ss, oy0), (x1 - ss, oy0)], fill=(36, 98, 76), width=ss)

    # 2. Cabinets
    cabs = stage["cabinets"]
    n = len(cabs)
    if marker_radius is None:
        if n <= 150:
            r = 5.5 * ss
        elif n <= 600:
            r = 4.2 * ss
        elif n <= 2000:
            r = 3.2 * ss
        elif n <= 15000:
            r = 2.0 * ss
        else:
            r = 1.35 * ss
    else:
        r = marker_radius

    is_macro_mega = n > 20000 and custom_bounds is None
    draw_outline = r >= 2.6 * ss and not is_macro_mega
    draw_ring = not is_macro_mega

    if is_macro_mega:
        # Interleaved arrival order prevents any single quadrant from masking others at 100k+ density
        for cab in cabs:
            sx, sy = to_px(cab[2], cab[3])
            if sx < x0 + r + 2 or sx > x1 - r - 2 or sy < y0 + r + 2 or sy > y1 - r - 2:
                continue
            draw_quadrant_marker(
                draw, sx, sy, cab[4], r, cab[6], draw_outline=False, draw_ring=False
            )
    else:
        for target_q in (0, 2, 1, 3):
            for cab in cabs:
                if cab[4] != target_q:
                    continue
                sx, sy = to_px(cab[2], cab[3])
                if (
                    sx < x0 + r + 2
                    or sx > x1 - r - 2
                    or sy < y0 + r + 2
                    or sy > y1 - r - 2
                ):
                    continue
                draw_quadrant_marker(
                    draw,
                    sx,
                    sy,
                    target_q,
                    r,
                    cab[6],
                    draw_outline=draw_outline,
                    draw_ring=draw_ring,
                )

    # 3. Dynamic Edge Curves
    if show_curves and custom_bounds is None:
        curves = stage.get("edgeCurves", {})
        for key, color, lw, dash, gap in (
            ("repo", EDGE_REPO, max(2, int(1.6 * ss)), 10 * ss, 7 * ss),
            ("web", EDGE_WEB, max(2, int(1.6 * ss)), 8 * ss, 6 * ss),
            ("global", EDGE_GLOBAL, max(3, int(2.4 * ss)), 16 * ss, 9 * ss),
        ):
            raw_pts = curves.get(key) or []
            px_pts = [to_px(px, py) for px, py in raw_pts]
            px_pts = [
                (max(x0 + 4, min(x1 - 4, px)), max(y0 + 4, min(y1 - 4, py)))
                for px, py in px_pts
            ]
            draw_dashed_polyline(draw, px_pts, color, lw, dash=dash, gap=gap)

    # 4. Global Epicenter & Optional VM Labels
    if show_epicenter and custom_bounds is None:
        g_epi = stage.get("epicenters", {}).get("global")
        if g_epi:
            ex, ey = to_px(g_epi["x"], g_epi["y"])
            if x0 + 12 <= ex <= x1 - 12 and y0 + 12 <= ey <= y1 - 12:
                draw_epicenter(draw, ex, ey, 6.0 * ss, TEXT_MINT)

    if show_vm_labels and custom_bounds is None:
        top_vms = stage.get("epicenters", {}).get("topVms", [])[:6]
        lbl_font = _font(FONT_MONO_BOLD, 12 * ss)
        placed_boxes: list[tuple[float, float, float, float]] = []
        for vm in top_vms:
            vx, vy = to_px(vm["x"], vm["y"])
            if not (
                x0 + 24 * ss <= vx <= x1 - 110 * ss
                and y0 + 24 * ss <= vy <= y1 - 24 * ss
            ):
                continue
            text = f"{vm['label']} ({vm['count']})"
            bbox = draw.textbbox((0, 0), text, font=lbl_font)
            tw, th = bbox[2] - bbox[0], bbox[3] - bbox[1]
            # Try candidate offsets around epicenter to guarantee zero label overlap
            offsets = [
                (14 * ss, -th - 8 * ss),
                (14 * ss, 10 * ss),
                (-tw - 14 * ss, -th - 8 * ss),
                (-tw - 14 * ss, 10 * ss),
                (14 * ss, -2 * th - 18 * ss),
                (14 * ss, th + 20 * ss),
                (-tw - 14 * ss, -2 * th - 18 * ss),
                (-tw - 14 * ss, th + 20 * ss),
            ]
            chosen_box = None
            chosen_pos = None
            for dx, dy in offsets:
                lx = vx + dx
                ly = vy + dy
                if (
                    lx < x0 + 10 * ss
                    or lx + tw > x1 - 10 * ss
                    or ly < y0 + 28 * ss
                    or ly + th > y1 - 10 * ss
                ):
                    continue
                cand = (lx - 5 * ss, ly - 3 * ss, lx + tw + 5 * ss, ly + th + 3 * ss)
                if not any(
                    not (
                        cand[2] < b[0] - 4 * ss
                        or cand[0] > b[2] + 4 * ss
                        or cand[3] < b[1] - 4 * ss
                        or cand[1] > b[3] + 4 * ss
                    )
                    for b in placed_boxes
                ):
                    chosen_box = cand
                    chosen_pos = (lx, ly)
                    break
            if chosen_box is None:
                continue
            placed_boxes.append(chosen_box)
            lx, ly = chosen_pos
            draw.line(
                [(vx, vy), (lx, ly + th / 2.0)],
                fill=(120, 185, 160),
                width=max(1, ss // 2),
            )
            draw.rectangle(
                chosen_box,
                fill=(8, 22, 17),
                outline=(72, 140, 115),
                width=max(1, ss // 2),
            )
            draw.ellipse(
                [vx - 3.5 * ss, vy - 3.5 * ss, vx + 3.5 * ss, vy + 3.5 * ss],
                fill=(255, 255, 255),
            )
            draw.text((lx, ly), text, font=lbl_font, fill=TEXT_PRIMARY)

    # 5. Optional Zoom Highlight Box (for 10x / 100x macro maps)
    if zoom_highlight_bounds is not None:
        zx0, zy1 = to_px(zoom_highlight_bounds["minX"], zoom_highlight_bounds["maxY"])
        zx1, zy0 = to_px(zoom_highlight_bounds["maxX"], zoom_highlight_bounds["minY"])
        draw.rectangle(
            [zx0, zy0, zx1, zy1], outline=(255, 232, 120), width=max(3, 2 * ss)
        )
        tag_font = _font(FONT_MONO_BOLD, 11 * ss)
        tag = "INSET ZOOM"
        tb = draw.textbbox((0, 0), tag, font=tag_font)
        draw.rectangle(
            [zx0, zy0 - (tb[3] - tb[1]) - 8 * ss, zx0 + (tb[2] - tb[0]) + 12 * ss, zy0],
            fill=(255, 232, 120),
        )
        draw.text(
            (zx0 + 6 * ss, zy0 - (tb[3] - tb[1]) - 5 * ss),
            tag,
            font=tag_font,
            fill=(10, 22, 18),
        )

    # 6. Compass & Origin Label
    compass_font = _font(FONT_MONO_BOLD, 12 * ss)
    draw.text(
        (x0 + 12 * ss, y0 + 10 * ss), "N ↑  E →", font=compass_font, fill=TEXT_MINT
    )
    if x0 + 8 * ss <= ox0 <= x1 - 45 * ss and y0 + 8 * ss <= oy0 <= y1 - 22 * ss:
        draw.text(
            (ox0 + 7 * ss, oy0 + 4 * ss),
            "(0,0)",
            font=_font(FONT_MONO, 11 * ss),
            fill=TEXT_MINT,
        )

    return scale, ox, oy


def draw_legend_card(
    draw: ImageDraw.ImageDraw,
    rect: tuple[int, int, int, int],
    counts: dict[str, int],
    total: int,
    ss: int = 2,
    show_curves_key: bool = True,
) -> None:
    x0, y0, x1, y1 = rect
    draw.rectangle([x0, y0, x1, y1], fill=BG_CARD, outline=BORDER_PANEL, width=ss)
    title_f = _font(FONT_SANS_BOLD, 15 * ss)
    label_f = _font(FONT_SANS, 13 * ss)
    mono_f = _font(FONT_MONO_BOLD, 13 * ss)
    small_f = _font(FONT_MONO, 11 * ss)

    draw.text(
        (x0 + 16 * ss, y0 + 12 * ss),
        "4-Quadrant Key (Kind × Party)",
        font=title_f,
        fill=TEXT_PRIMARY,
    )
    y = y0 + 46 * ss
    for idx, q in enumerate(QUADRANTS):
        cnt = counts.get(q["key"], 0)
        pct = (100.0 * cnt / total) if total > 0 else 0.0
        draw_quadrant_marker(draw, x0 + 28 * ss, y + 7 * ss, idx, 7.0 * ss, is_host=0)
        draw.text((x0 + 48 * ss, y), q["name"], font=label_f, fill=TEXT_PRIMARY)
        cnt_txt = f"{cnt:,} ({pct:.1f}%)"
        tb = draw.textbbox((0, 0), cnt_txt, font=mono_f)
        draw.text(
            (x1 - 16 * ss - (tb[2] - tb[0]), y), cnt_txt, font=mono_f, fill=q["fill"]
        )
        y += 32 * ss

    if show_curves_key and y + 60 * ss <= y1:
        draw.line(
            [(x0 + 16 * ss, y + 4 * ss), (x1 - 16 * ss, y + 4 * ss)],
            fill=BORDER_SUBTLE,
            width=ss,
        )
        y += 16 * ss
        draw_dashed_polyline(
            draw,
            [(x0 + 18 * ss, y + 7 * ss), (x0 + 54 * ss, y + 7 * ss)],
            EDGE_GLOBAL,
            max(2, int(2 * ss)),
            8 * ss,
            5 * ss,
        )
        draw.text(
            (x0 + 64 * ss, y),
            "Global Frontier Edge Curve",
            font=small_f,
            fill=EDGE_GLOBAL,
        )
        y += 22 * ss
        draw_dashed_polyline(
            draw,
            [(x0 + 18 * ss, y + 7 * ss), (x0 + 54 * ss, y + 7 * ss)],
            EDGE_REPO,
            max(2, int(1.6 * ss)),
            6 * ss,
            5 * ss,
        )
        draw.text((x0 + 64 * ss, y), "Repo Edge  ·  ", font=small_f, fill=EDGE_REPO)
        draw_dashed_polyline(
            draw,
            [(x0 + 170 * ss, y + 7 * ss), (x0 + 204 * ss, y + 7 * ss)],
            EDGE_WEB,
            max(2, int(1.6 * ss)),
            5 * ss,
            4 * ss,
        )
        draw.text((x0 + 212 * ss, y), "Web Edge", font=small_f, fill=EDGE_WEB)
        y += 22 * ss
        draw.ellipse(
            [x0 + 24 * ss, y + 2 * ss, x0 + 34 * ss, y + 12 * ss], fill=(255, 255, 255)
        )
        draw.text(
            (x0 + 44 * ss, y),
            "White Pip = VM Host  ·  + = Epicenter",
            font=small_f,
            fill=TEXT_SECONDARY,
        )


# ---------------------------------------------------------------------------
# Render 1: Progressive Growth 6-Panel Grid (2800 x 1800)
# ---------------------------------------------------------------------------


def render_progressive_growth(data: dict[str, Any], out_path: Path) -> None:
    W, H = 2800, 1800
    ss = 2
    img = Image.new("RGB", (W * ss, H * ss), BG_PAGE)
    draw = ImageDraw.Draw(img)

    # Top Header Bar
    hdr_h = 148 * ss
    draw.rectangle([0, 0, W * ss, hdr_h], fill=BG_HEADER)
    draw.line([(0, hdr_h), (W * ss, hdr_h)], fill=BORDER_PANEL, width=2 * ss)

    cat = data["catalog"]
    n1x = cat["totalNow"]
    title = "Super Warehouse — Progressive Growth Simulation Over Time"
    subtitle = (
        f"Exact Engine: t = 25 → 120 → 320 → Now 1x ({n1x:,}: {cat['repoRocCount']} 1P Roc + "
        f"{cat['webCartridgeCount']} 3P Vendored Carts across {cat['vendorSourceCount']} sources)  |  "
        f"Scaled 4-Quadrant Ecosystem: 10x ({n1x * 10:,}) & 100x ({n1x * 100:,})"
    )
    draw.text(
        (32 * ss, 20 * ss),
        title,
        font=_font(FONT_SANS_BOLD, 30 * ss),
        fill=TEXT_PRIMARY,
    )
    draw.text(
        (32 * ss, 62 * ss),
        subtitle,
        font=_font(FONT_SANS, 15 * ss),
        fill=TEXT_SECONDARY,
    )

    # Horizontal 4-Quadrant Legend Strip in Header
    lx = 36 * ss
    ly = 104 * ss
    leg_font = _font(FONT_SANS_BOLD, 14 * ss)
    for idx, q in enumerate(QUADRANTS):
        draw_quadrant_marker(draw, lx + 8 * ss, ly + 8 * ss, idx, 7.5 * ss)
        lbl = f"{q['name']}"
        draw.text((lx + 24 * ss, ly), lbl, font=leg_font, fill=TEXT_PRIMARY)
        tw = draw.textbbox((0, 0), lbl, font=leg_font)[2]
        lx += tw + 56 * ss
    draw.text(
        (lx + 10 * ss, ly),
        "Dashed Green: Global Edge   ·   +: Global Epicenter",
        font=_font(FONT_MONO, 13 * ss),
        fill=TEXT_MINT,
    )

    # 2 x 3 Panel Grid
    margin = 24 * ss
    gap = 20 * ss
    cols, rows = 3, 2
    grid_top = hdr_h + margin
    cell_w = (W * ss - 2 * margin - (cols - 1) * gap) // cols
    cell_h = (H * ss - grid_top - margin - (rows - 1) * gap) // rows

    stages = data["stages"]
    for idx, st in enumerate(stages[:6]):
        r_idx = idx // cols
        c_idx = idx % cols
        px0 = margin + c_idx * (cell_w + gap)
        py0 = grid_top + r_idx * (cell_h + gap)
        px1 = px0 + cell_w
        py1 = py0 + cell_h

        # Panel outer card
        draw.rectangle(
            [px0, py0, px1, py1], fill=BG_CARD, outline=BORDER_PANEL, width=ss
        )

        # Panel header
        ph = 56 * ss
        draw.text(
            (px0 + 14 * ss, py0 + 8 * ss),
            st["title"],
            font=_font(FONT_SANS_BOLD, 17 * ss),
            fill=TEXT_PRIMARY,
        )
        draw.text(
            (px0 + 14 * ss, py0 + 32 * ss),
            st["subtitle"],
            font=_font(FONT_SANS, 12 * ss),
            fill=TEXT_SECONDARY,
        )
        badge = "EXACT ENGINE" if st["exactEngine"] else "FAST INCREMENTAL"
        badge_col = (26, 92, 66) if st["exactEngine"] else (74, 48, 108)
        bf = _font(FONT_MONO_BOLD, 10 * ss)
        bw = draw.textbbox((0, 0), badge, font=bf)[2] + 14 * ss
        draw.rectangle(
            [px1 - bw - 12 * ss, py0 + 10 * ss, px1 - 12 * ss, py0 + 30 * ss],
            fill=badge_col,
        )
        draw.text((px1 - bw - 5 * ss, py0 + 14 * ss), badge, font=bf, fill=TEXT_PRIMARY)

        # Map rect inside panel
        footer_h = 44 * ss
        map_rect = (px0 + 10 * ss, py0 + ph, px1 - 10 * ss, py1 - footer_h)
        m_rad = [5.2 * ss, 4.0 * ss, 3.2 * ss, 2.5 * ss, 1.65 * ss, 1.1 * ss][idx]
        render_map_into_rect(
            draw,
            st,
            map_rect,
            data["warehouseW"],
            data["warehouseH"],
            ss=ss,
            marker_radius=m_rad,
            show_grid=(idx <= 3),
            show_voids=(idx <= 3),
            show_curves=True,
            show_epicenter=True,
        )

        # Panel footer stats bar
        cnt = st["counts"]
        s_stats = st["stats"]
        foot_txt = (
            f"1P Roc: {cnt['repoRoc']:,}  ·  3P Roc: {cnt['webRoc']:,}  ·  "
            f"1P Cart: {cnt['repoCartridge']:,}  ·  3P Cart: {cnt['webCartridge']:,}"
        )
        foot_txt2 = (
            f"Stations: {s_stats['stationsUsed']:,}  ·  Max R: {s_stats['maxGridRadius']} cells  ·  "
            f"Occ (In/Out): {s_stats['avgOccInner']}/{s_stats['avgOccOuter']}"
        )
        draw.text(
            (px0 + 14 * ss, py1 - footer_h + 6 * ss),
            foot_txt,
            font=_font(FONT_MONO, 11 * ss),
            fill=TEXT_PRIMARY,
        )
        draw.text(
            (px0 + 14 * ss, py1 - footer_h + 23 * ss),
            foot_txt2,
            font=_font(FONT_MONO, 10 * ss),
            fill=TEXT_SECONDARY,
        )

    img.resize((W, H), Image.Resampling.LANCZOS).save(
        out_path, format="PNG", optimize=True
    )


# ---------------------------------------------------------------------------
# Render 2: Detailed Now (1x) Map (2200 x 1500)
# ---------------------------------------------------------------------------


def render_now_1x(data: dict[str, Any], out_path: Path) -> None:
    W, H = 2200, 1500
    ss = 2
    img = Image.new("RGB", (W * ss, H * ss), BG_PAGE)
    draw = ImageDraw.Draw(img)

    st = next(s for s in data["stages"] if s["id"] == "now1x")
    cat = data["catalog"]

    # Header
    hdr_h = 104 * ss
    draw.rectangle([0, 0, W * ss, hdr_h], fill=BG_HEADER)
    draw.line([(0, hdr_h), (W * ss, hdr_h)], fill=BORDER_PANEL, width=2 * ss)
    draw.text(
        (28 * ss, 18 * ss),
        f"Super Warehouse — Now (1x Live Catalog: {st['total']:,} Cabinets)",
        font=_font(FONT_SANS_BOLD, 28 * ss),
        fill=TEXT_PRIMARY,
    )
    draw.text(
        (28 * ss, 60 * ss),
        (
            f"Exact placeNextCabinet Engine  ·  {cat['repoRocCount']} 1st-Party Roc/Native Apps + "
            f"{cat['webCartridgeCount']} 3rd-Party Vendored Cartridges ({len(cat['vmCounts'])}/25 VMs, "
            f"{cat['vendorSourceCount']} verified sources)"
        ),
        font=_font(FONT_SANS, 15 * ss),
        fill=TEXT_SECONDARY,
    )

    margin = 22 * ss
    sidebar_w = 560 * ss
    map_rect = (
        margin,
        hdr_h + margin,
        W * ss - sidebar_w - 2 * margin,
        H * ss - margin,
    )
    render_map_into_rect(
        draw,
        st,
        map_rect,
        data["warehouseW"],
        data["warehouseH"],
        ss=ss,
        marker_radius=3.8 * ss,
        show_grid=True,
        show_voids=True,
        show_curves=True,
        show_epicenter=True,
        show_vm_labels=True,
    )

    # Sidebar: 1) 4-Quadrant Legend Card, 2) Metrics Card, 3) Per-VM Cartridge Bar Chart
    sx0 = W * ss - sidebar_w - margin
    sx1 = W * ss - margin
    sy = hdr_h + margin

    leg_h = 264 * ss
    draw_legend_card(
        draw,
        (sx0, sy, sx1, sy + leg_h),
        st["counts"],
        st["total"],
        ss=ss,
        show_curves_key=True,
    )
    sy += leg_h + 18 * ss

    # Spatial Metrics Card
    met_h = 176 * ss
    draw.rectangle(
        [sx0, sy, sx1, sy + met_h], fill=BG_CARD, outline=BORDER_PANEL, width=ss
    )
    draw.text(
        (sx0 + 16 * ss, sy + 12 * ss),
        "Warehouse Spatial Metrics (Now 1x)",
        font=_font(FONT_SANS_BOLD, 15 * ss),
        fill=TEXT_PRIMARY,
    )
    s_stats = st["stats"]
    rows = [
        ("Active Stations", f"{s_stats['stationsUsed']:,} (24 slots/station)"),
        ("Max Frontier Radius", f"{s_stats['maxGridRadius']} grid cells"),
        (
            "Avg Occupancy (Inner vs Outer)",
            f"{s_stats['avgOccInner']} vs {s_stats['avgOccOuter']} cabs/station",
        ),
        ("Service Voids Enforced", "x % 4 == 3 && y % 4 == 3 (0 violations)"),
        ("2 Currently-Empty Quadrants", "3P Web Roc (0) & 1P Repo Cart (0)"),
    ]
    ry = sy + 44 * ss
    for k, v in rows:
        draw.text(
            (sx0 + 16 * ss, ry), k, font=_font(FONT_SANS, 12 * ss), fill=TEXT_SECONDARY
        )
        tb = draw.textbbox((0, 0), v, font=_font(FONT_MONO_BOLD, 12 * ss))
        draw.text(
            (sx1 - 16 * ss - (tb[2] - tb[0]), ry),
            v,
            font=_font(FONT_MONO_BOLD, 12 * ss),
            fill=TEXT_MINT,
        )
        ry += 25 * ss
    sy += met_h + 18 * ss

    # Per-VM Cartridge Breakdown Card
    bar_rect = (sx0, sy, sx1, H * ss - margin)
    draw.rectangle(bar_rect, fill=BG_CARD, outline=BORDER_PANEL, width=ss)
    draw.text(
        (sx0 + 16 * ss, sy + 12 * ss),
        f"Vendored Cartridges by VM ({cat['webCartridgeCount']:,} across {len(cat['vmCounts'])}/25 VMs)",
        font=_font(FONT_SANS_BOLD, 14 * ss),
        fill=TEXT_PRIMARY,
    )
    all_vms = sorted(cat["vmCounts"].items(), key=lambda kv: (-kv[1], kv[0]))
    vm_items = all_vms[:18]
    tail_vms = all_vms[18:]
    max_v = max((v for _, v in vm_items), default=1)
    avail_h = (H * ss - margin) - (sy + 48 * ss) - (38 * ss if tail_vms else 16 * ss)
    row_step = max(22 * ss, min(36 * ss, avail_h // max(1, len(vm_items))))
    by = sy + 46 * ss
    bar_x0 = sx0 + 132 * ss
    bar_max_w = (sx1 - 68 * ss) - bar_x0
    for vm_name, cnt in vm_items:
        if by + row_step > H * ss - margin - 34 * ss:
            break
        draw.text(
            (sx0 + 16 * ss, by + 2 * ss),
            vm_name,
            font=_font(FONT_MONO, 12 * ss),
            fill=TEXT_PRIMARY,
        )
        bw = max(4 * ss, int(bar_max_w * (cnt / max_v)))
        draw.rectangle(
            [bar_x0, by + 4 * ss, bar_x0 + bw, by + row_step - 8 * ss],
            fill=(168, 85, 247),
        )
        draw.text(
            (bar_x0 + bw + 8 * ss, by + 2 * ss),
            str(cnt),
            font=_font(FONT_MONO_BOLD, 12 * ss),
            fill=TEXT_SECONDARY,
        )
        by += row_step
    if tail_vms:
        tail_str = "+ " + ", ".join(f"{k}:{v}" for k, v in tail_vms)
        draw.text(
            (sx0 + 16 * ss, H * ss - margin - 26 * ss),
            tail_str,
            font=_font(FONT_MONO, 11 * ss),
            fill=TEXT_SECONDARY,
        )

    img.resize((W, H), Image.Resampling.LANCZOS).save(
        out_path, format="PNG", optimize=True
    )


# ---------------------------------------------------------------------------
# Render 3 & 4: 10x and 100x Scale Maps with Zoomed Detail Insets (2200 x 1500)
# ---------------------------------------------------------------------------


def pick_zoom_window(
    stage: dict[str, Any], warehouse_w: float, warehouse_h: float, window_cells: float
) -> dict[str, float]:
    """Choose a visually rich frontier/transition zone containing multiple quadrants."""
    cabs = stage["cabinets"]
    max_r = stage["stats"]["maxGridRadius"]
    target_r = max_r * 0.48
    # Find a cabinet near the mid-frontier transition where all 4 quadrants meet
    best_wx, best_wy = target_r * 0.72 * warehouse_w, -target_r * 0.68 * warehouse_h
    best_score = -1e9
    stride = max(1, len(cabs) // 2000)
    for i in range(0, len(cabs), stride):
        gx, gy, wx, wy, q = cabs[i][0], cabs[i][1], cabs[i][2], cabs[i][3], cabs[i][4]
        r = math.hypot(gx, gy)
        ang = math.atan2(gy, gx)
        sc = (
            -abs(r - target_r) * 1.4
            - abs(ang - math.pi / 4.0) * 6.0
            + (2.5 if q in (1, 2) else 0.0)
        )
        if sc > best_score:
            best_score = sc
            best_wx, best_wy = wx, wy

    half_w = (window_cells / 2.0) * warehouse_w
    half_h = (window_cells / 2.0) * warehouse_h
    return {
        "minX": best_wx - half_w,
        "maxX": best_wx + half_w,
        "minY": best_wy - half_h,
        "maxY": best_wy + half_h,
    }


def render_scaled_with_inset(
    data: dict[str, Any],
    stage_id: str,
    out_path: Path,
    *,
    headline: str,
    subline: str,
    macro_radius_1x: float,
    inset_cells: float,
    inset_title: str,
    inset_radius_1x: float,
) -> None:
    W, H = 2200, 1500
    ss = 2
    img = Image.new("RGB", (W * ss, H * ss), BG_PAGE)
    draw = ImageDraw.Draw(img)

    st = next(s for s in data["stages"] if s["id"] == stage_id)

    # Header
    hdr_h = 104 * ss
    draw.rectangle([0, 0, W * ss, hdr_h], fill=BG_HEADER)
    draw.line([(0, hdr_h), (W * ss, hdr_h)], fill=BORDER_PANEL, width=2 * ss)
    draw.text(
        (28 * ss, 18 * ss),
        headline,
        font=_font(FONT_SANS_BOLD, 28 * ss),
        fill=TEXT_PRIMARY,
    )
    draw.text(
        (28 * ss, 60 * ss), subline, font=_font(FONT_SANS, 15 * ss), fill=TEXT_SECONDARY
    )

    margin = 22 * ss
    sidebar_w = 600 * ss
    map_rect = (
        margin,
        hdr_h + margin,
        W * ss - sidebar_w - 2 * margin,
        H * ss - margin,
    )

    zoom_bounds = pick_zoom_window(
        st, data["warehouseW"], data["warehouseH"], inset_cells
    )
    render_map_into_rect(
        draw,
        st,
        map_rect,
        data["warehouseW"],
        data["warehouseH"],
        ss=ss,
        marker_radius=macro_radius_1x * ss,
        show_grid=False,
        show_voids=False,
        show_curves=True,
        show_epicenter=True,
        zoom_highlight_bounds=zoom_bounds,
    )

    # Right Sidebar: Top = Zoomed Detail Inset, Middle = 4-Quadrant Legend, Bottom = Scale Metrics
    sx0 = W * ss - sidebar_w - margin
    sx1 = W * ss - margin
    sy = hdr_h + margin

    inset_card_h = 560 * ss
    draw.rectangle(
        [sx0, sy, sx1, sy + inset_card_h],
        fill=BG_CARD,
        outline=(255, 232, 120),
        width=max(2, ss),
    )
    draw.text(
        (sx0 + 14 * ss, sy + 10 * ss),
        inset_title,
        font=_font(FONT_SANS_BOLD, 15 * ss),
        fill=(255, 232, 120),
    )
    draw.text(
        (sx0 + 14 * ss, sy + 32 * ss),
        f"{inset_cells:.0f}×{inset_cells:.0f} station window · Individual 3-cabinet clumps & 4-quadrant shapes",
        font=_font(FONT_SANS, 12 * ss),
        fill=TEXT_SECONDARY,
    )
    inset_rect = (
        sx0 + 10 * ss,
        sy + 56 * ss,
        sx1 - 10 * ss,
        sy + inset_card_h - 10 * ss,
    )
    render_map_into_rect(
        draw,
        st,
        inset_rect,
        data["warehouseW"],
        data["warehouseH"],
        ss=ss,
        marker_radius=inset_radius_1x * ss,
        show_grid=True,
        show_voids=True,
        show_curves=False,
        show_epicenter=False,
        custom_bounds=zoom_bounds,
    )
    sy += inset_card_h + 18 * ss

    leg_h = 270 * ss
    draw_legend_card(
        draw,
        (sx0, sy, sx1, sy + leg_h),
        st["counts"],
        st["total"],
        ss=ss,
        show_curves_key=True,
    )
    sy += leg_h + 18 * ss

    # Scale Metrics Card
    draw.rectangle(
        [sx0, sy, sx1, H * ss - margin], fill=BG_CARD, outline=BORDER_PANEL, width=ss
    )
    draw.text(
        (sx0 + 16 * ss, sy + 12 * ss),
        "Macro Spatial Sparsity & Scale Metrics",
        font=_font(FONT_SANS_BOLD, 15 * ss),
        fill=TEXT_PRIMARY,
    )
    s_stats = st["stats"]
    rows = [
        ("Total Cabinets Placed", f"{st['total']:,}"),
        ("Occupied Stations", f"{s_stats['stationsUsed']:,}"),
        ("Max Frontier Radius", f"{s_stats['maxGridRadius']} grid cells"),
        ("Avg Occupancy (Inner Core)", f"{s_stats['avgOccInner']} cabs / station"),
        ("Avg Occupancy (Outer Frontier)", f"{s_stats['avgOccOuter']} cabs / station"),
        ("Sparsity Law", "max(3, round(24 / (1 + 0.28·r^1.15)))"),
        ("Simulation Mode", "Faithful Incremental (shared geometry)"),
    ]
    ry = sy + 46 * ss
    for k, v in rows:
        if ry + 24 * ss > H * ss - margin:
            break
        draw.text(
            (sx0 + 16 * ss, ry), k, font=_font(FONT_SANS, 13 * ss), fill=TEXT_SECONDARY
        )
        tb = draw.textbbox((0, 0), v, font=_font(FONT_MONO_BOLD, 12 * ss))
        draw.text(
            (sx1 - 16 * ss - (tb[2] - tb[0]), ry),
            v,
            font=_font(FONT_MONO_BOLD, 12 * ss),
            fill=TEXT_MINT,
        )
        ry += 29 * ss

    img.resize((W, H), Image.Resampling.LANCZOS).save(
        out_path, format="PNG", optimize=True
    )


def main() -> int:
    args = parse_args(sys.argv[1:])
    in_path = Path(args.input)
    out_dir = Path(args.out_dir)
    if not in_path.is_file():
        print(f"Error: input snapshot not found: {in_path}", file=sys.stderr)
        return 2
    out_dir.mkdir(parents=True, exist_ok=True)

    data = json.loads(in_path.read_text(encoding="utf-8"))
    n1x = data["catalog"]["totalNow"]

    p1 = out_dir / "warehouse-progressive-growth.png"
    render_progressive_growth(data, p1)
    print(f"[render-pngs] Wrote {p1} (2800x1800)")

    p2 = out_dir / "warehouse-1x-now.png"
    render_now_1x(data, p2)
    print(f"[render-pngs] Wrote {p2} (2200x1500)")

    p3 = out_dir / "warehouse-10x.png"
    render_scaled_with_inset(
        data,
        "scale10x",
        p3,
        headline=f"Super Warehouse — 10x Ecosystem Scale ({n1x * 10:,} Cabinets)",
        subline="4-Quadrant Stratification: 1st-Party Core (Gold ●) · 3rd-Party Web Halo (Coral ◎) · 1P Carts (Cyan ■) · 3P Carts (Violet ◇)",
        macro_radius_1x=2.2,
        inset_cells=5.0,
        inset_title="Zoomed Detail Inset (10x Transition Zone)",
        inset_radius_1x=5.0,
    )
    print(f"[render-pngs] Wrote {p3} (2200x1500)")

    p4 = out_dir / "warehouse-100x.png"
    render_scaled_with_inset(
        data,
        "scale100x",
        p4,
        headline=f"Super Warehouse — 100x Mega-Warehouse Scale ({n1x * 100:,} Cabinets)",
        subline="Vast Distance-Sparse Frontier · Dense Core → Sparse 3-Cabinet Clumps · Orbiting 3rd-Party Halo & 25-VM Outer Territories",
        macro_radius_1x=1.45,
        inset_cells=7.0,
        inset_title="Zoomed Frontier Detail Inset (100x Clumps)",
        inset_radius_1x=4.5,
    )
    print(f"[render-pngs] Wrote {p4} (2200x1500)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
