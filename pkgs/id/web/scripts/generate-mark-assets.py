#!/usr/bin/env python3
"""Generate the eight ID mark colorways as app assets.

Sources (committed beside the web bundle, see BASE.md in the logo record):
  src/assets/mark-source/foreground.png  -- v15 counteredge foreground art
                                            (1600x1600 RGB on black; the
                                            alpha of the mark is its max
                                            channel, per the v16 method)
  src/assets/mark-source/background.png  -- v16 CRT background layer
                                            (1080x1080 RGB)

Method (the frozen v16 construction, BASE.md "Colorways"):
  * Composite geometry on the 1080 canvas: foreground scaled by 0.474,
    placed at offset (98, 117).
  * Each colorway rotates each layer in float HSV (saturation/value
    untouched) so the layer's dominant hue lands on the target hue:
    foreground targets -- green 135, orange 34, purple 275, red 355,
    yellow 55, pink 330; background targets match, except orange uses 32.
    Cyan is the identity colorway (the original art untouched: foreground
    at 182.8 deg on the unrotated blue background). White desaturates
    both layers.
  * Because only hue rotates, the value channel of every colorway is
    identical to the cyan master's; the script asserts that as an oracle.

Outputs:
  src/assets/mark-<color>.png                          web composite, 512px
  pkgs/id/android/launchpad/src/main/res/drawable-nodpi/
      mark_<color>.png                                 composite, 432px
      mark_<color>_foreground.png                      adaptive-icon fg
      mark_<color>_background.png                      adaptive-icon bg

Run: python3 scripts/generate-mark-assets.py [--check]
  --check verifies the frozen composites in the logo record instead of
  writing outputs (mean |diff| per channel against id-logo-v16-*.png).

Argument contract (#3352): the whole command line is the single optional
boolean flag --check. Anything else is a usage error (exit 2), rejected
before any file is read or written.
"""

import colorsys
import os
import sys

import numpy as np
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
WEB = os.path.dirname(HERE)
REPO_ID = os.path.dirname(WEB)  # pkgs/id
SRC = os.path.join(WEB, "src", "assets", "mark-source")
WEB_ASSETS = os.path.join(WEB, "src", "assets")
ANDROID_RES = os.path.join(
    REPO_ID, "android", "launchpad", "src", "main", "res", "drawable-nodpi"
)

CANVAS = 1080
FG_SCALE = 0.474  # of the 1600px foreground source, on the 1080 canvas
FG_OFFSET = (98, 117)

# color -> (foreground target, background target). A float is a target hue
# in degrees; "identity" leaves the layer untouched (cyan is the original
# art: foreground at 182.8 deg on the unrotated blue CRT background);
# None desaturates (white).
COLORWAYS = [
    ("green", 135.0, 135.0),
    ("cyan", "identity", "identity"),
    ("orange", 34.0, 32.0),
    ("purple", 275.0, 275.0),
    ("red", 355.0, 355.0),
    ("yellow", 55.0, 55.0),
    ("pink", 330.0, 330.0),
    ("white", None, None),
]
DEFAULT = "green"


def rgb_to_hsv(arr):
    """arr: float RGB in [0,1], shape (..., 3) -> HSV arrays (h in degrees)."""
    r, g, b = arr[..., 0], arr[..., 1], arr[..., 2]
    mx = arr.max(axis=-1)
    mn = arr.min(axis=-1)
    chroma = mx - mn
    hue = np.zeros_like(mx)
    nz = chroma > 1e-12
    # red max
    m = nz & (mx == r)
    hue[m] = (60.0 * ((g - b)[m] / chroma[m]) + 360.0) % 360.0
    m = nz & (mx == g)
    hue[m] = 60.0 * ((b - r)[m] / chroma[m]) + 120.0
    m = nz & (mx == b)
    hue[m] = 60.0 * ((r - g)[m] / chroma[m]) + 240.0
    sat = np.where(mx > 1e-12, chroma / np.maximum(mx, 1e-12), 0.0)
    return hue, sat, mx


def hsv_to_rgb(hue, sat, val):
    h = (hue % 360.0) / 60.0
    c = val * sat
    x = c * (1.0 - np.abs(h % 2.0 - 1.0))
    z = np.zeros_like(c)
    conds = [
        (h < 1, (c, x, z)),
        ((h >= 1) & (h < 2), (x, c, z)),
        ((h >= 2) & (h < 3), (z, c, x)),
        ((h >= 3) & (h < 4), (z, x, c)),
        ((h >= 4) & (h < 5), (x, z, c)),
        (h >= 5, (c, z, x)),
    ]
    out = np.zeros(h.shape + (3,), dtype=np.float64)
    for mask, rgb in conds:
        for ch in range(3):
            out[..., ch] = np.where(mask, rgb[ch], out[..., ch])
    m = val - c
    return out + m[..., None]


def dominant_hue(arr):
    """Hue of the layer's mean color (the v16 pipeline's measure: the hue
    of the per-channel mean over the whole layer)."""
    mean = arr.reshape(-1, arr.shape[-1]).mean(axis=0)
    h, _, _ = colorsys.rgb_to_hsv(float(mean[0]), float(mean[1]), float(mean[2]))
    return h * 360.0


def recolor(arr, target):
    """Rotate hue so the layer's dominant hue lands on target.

    target "identity" returns the layer untouched; None desaturates.
    """
    if target == "identity":
        return arr.copy()
    hue, sat, val = rgb_to_hsv(arr)
    if target is None:
        sat = np.zeros_like(sat)
    else:
        hue = hue + (target - dominant_hue(arr))
    return hsv_to_rgb(hue, sat, val)


def to_img(arr):
    return Image.fromarray((np.clip(arr, 0.0, 1.0) * 255.0 + 0.5).astype(np.uint8), "RGB")


def load_layer(path):
    return np.asarray(Image.open(path).convert("RGB"), dtype=np.float64) / 255.0


def build_layers():
    fg_src = Image.open(os.path.join(SRC, "foreground.png")).convert("RGB")
    bg_src = load_layer(os.path.join(SRC, "background.png"))
    # Foreground as RGBA: color from the source, alpha = max channel (the
    # v16 method: the art is lit art on black, black reads as transparent).
    fg_small = fg_src.resize(
        (round(1600 * FG_SCALE), round(1600 * FG_SCALE)), Image.LANCZOS
    )
    fg_rgb = np.asarray(fg_small, dtype=np.float64) / 255.0
    fg_alpha = fg_rgb.max(axis=-1, keepdims=True)
    fg_rgba = np.concatenate([fg_rgb, fg_alpha], axis=-1)
    return fg_rgba, bg_src


def composite(fg_rgba, bg_rgb):
    """Place the foreground layer on the background at the locked geometry."""
    canvas = np.zeros((CANVAS, CANVAS, 4), dtype=np.float64)
    h, w = fg_rgba.shape[:2]
    x, y = FG_OFFSET
    canvas[y : y + h, x : x + w] = fg_rgba
    a = canvas[..., 3:4]
    return canvas[..., :3] * a + bg_rgb * (1.0 - a)


def fg_layer_image(fg_rgba):
    canvas = np.zeros((CANVAS, CANVAS, 4), dtype=np.float64)
    h, w = fg_rgba.shape[:2]
    x, y = FG_OFFSET
    canvas[y : y + h, x : x + w] = fg_rgba
    return Image.fromarray((canvas * 255.0 + 0.5).astype(np.uint8), "RGBA")


def parse_args(argv):
    check = False
    for arg in argv:
        if arg == "--check":
            check = True
        else:
            print(f"usage error: unaccounted argument {arg!r}", file=sys.stderr)
            print("usage: generate-mark-assets.py [--check]", file=sys.stderr)
            raise SystemExit(2)
    return check


def main():
    check = parse_args(sys.argv[1:])
    fg_rgba, bg = build_layers()
    fg_hue0 = dominant_hue(fg_rgba[..., :3])
    bg_hue0 = dominant_hue(bg)
    print(f"source dominant hues: foreground {fg_hue0:.2f} deg, background {bg_hue0:.2f} deg")

    masters = {}
    value_ref = None
    for name, fg_target, bg_target in COLORWAYS:
        fg_c = fg_rgba.copy()
        fg_c[..., :3] = recolor(fg_rgba[..., :3], fg_target)
        bg_c = recolor(bg, bg_target)
        comp = composite(fg_c, bg_c)
        masters[name] = (fg_c, bg_c, comp)
        # Oracle: hue rotation leaves the value channel untouched, so every
        # colorway's composite value channel equals the first one's.
        _, _, val = rgb_to_hsv(comp)
        if value_ref is None:
            value_ref = val
        else:
            dv = float(np.abs(val - value_ref).mean())
            assert dv <= 0.0005, f"{name}: value channel drifted (mean |dV| {dv:.5f})"
        if isinstance(fg_target, float):
            for layer, layer_arr, target in (
                ("foreground", fg_c[..., :3], fg_target),
                ("background", bg_c, bg_target),
            ):
                got = dominant_hue(layer_arr)
                err = abs((got - target + 180.0) % 360.0 - 180.0)
                assert err <= 1.0, f"{name}: {layer} dominant hue {got:.2f}, target {target}"
            print(f"{name}: layer hues on target (fg {fg_target}, bg {bg_target})")
        elif fg_target is None:
            _, sat, _ = rgb_to_hsv(comp)
            print(f"{name}: max saturation {float(sat.max()):.4f} (desaturated)")
        else:
            print(f"{name}: identity colorway (layers untouched)")

    if check:
        logos = os.environ.get("ID_LOGO_RECORD", "")
        shipped = {
            "cyan": "id-logo-v16-on-crt.png",
            "green": "id-logo-v16-green.png",
            "orange": "id-logo-v16-orange.png",
            "purple": "id-logo-v16-purple.png",
            "red": "id-logo-v16-red.png",
            "yellow": "id-logo-v16-yellow.png",
            "pink": "id-logo-v16-pink.png",
            "white": "id-logo-v16-white.png",
        }
        for name, fname in shipped.items():
            ref = load_layer(os.path.join(logos, fname))
            diff = float(np.abs(masters[name][2] - ref).mean()) * 255.0
            print(f"{name}: mean |diff| vs shipped composite {diff:.3f} / 255")
            assert diff < 1.0, f"{name}: regenerated master diverges from shipped art"
        print("CHECK PASS: regenerated masters match the frozen shipped composites")
        return

    os.makedirs(WEB_ASSETS, exist_ok=True)
    os.makedirs(ANDROID_RES, exist_ok=True)
    for name, (fg_c, bg_c, comp) in masters.items():
        comp_img = to_img(comp)
        comp_img.resize((512, 512), Image.LANCZOS).save(
            os.path.join(WEB_ASSETS, f"mark-{name}.png")
        )
        comp_img.resize((432, 432), Image.LANCZOS).save(
            os.path.join(ANDROID_RES, f"mark_{name}.png")
        )
        fg_layer_image(fg_c).resize((432, 432), Image.LANCZOS).save(
            os.path.join(ANDROID_RES, f"mark_{name}_foreground.png")
        )
        to_img(bg_c).resize((432, 432), Image.LANCZOS).save(
            os.path.join(ANDROID_RES, f"mark_{name}_background.png")
        )
        print(f"{name}: assets written")
    print(f"default colorway: {DEFAULT}")


if __name__ == "__main__":
    main()
