#!/usr/bin/env python3
"""Generate the eight ID mark colorways as app assets.

Sources (committed beside the web bundle, see BASE.md in the logo record):
  src/assets/mark-source/foreground.png  -- v20-A "iD below+tight"
                                            foreground layer (1080x1080
                                            RGBA, green; lowercase i tight
                                            against the D, i dot slightly
                                            below the D's cut corner,
                                            letters as large as the mask
                                            allows, pair centered on the
                                            background; extracted from the
                                            approved composite by
                                            uncompositing over the green
                                            CRT background, reconstruction
                                            mean |diff| 0.44/255)
  src/assets/mark-source/background.png  -- v16 CRT background layer
                                            (1080x1080 RGB)

Method (the v16 colorway construction, BASE.md "Colorways", on the
v20-A geometry, which is baked into the foreground layer):
  * Each colorway rotates each layer in float HSV (saturation/value
    untouched) so the layer's dominant hue lands on the target hue:
    foreground targets -- cyan 182.8, orange 34, purple 275, red 355,
    yellow 55, pink 330; background targets match, except orange uses
    32 and cyan leaves the blue CRT background unrotated. Green is the
    identity foreground (the approved art untouched) on the background
    rotated to 135. White desaturates both layers.
  * Because only hue rotates, the value channel of every colorway is
    identical to the green master's; the script asserts that as an oracle.
  * The monochrome (Android 13+ themed-icon) layer is authored from the
    foreground alpha: a smoothstep of alpha gives the glyph silhouette
    (dot, stem, D, pulse) as white-on-transparent, shared by all
    colorways.

Outputs:
  src/assets/mark-<color>.png                          web composite, 512px
  pkgs/id/android/launchpad/src/main/res/drawable-nodpi/
      mark_<color>.png                                 composite, 432px
      mark_<color>_foreground.png                      adaptive-icon fg
      mark_<color>_background.png                      adaptive-icon bg
      mark_monochrome.png                              themed-icon layer
      splash_<color>.jpg                               1080x2400 full-page boot splash
  pkgs/id/android/launchpad/src/main/res/mipmap-<density>/
      launchpad_icon_<color>.png                       legacy icon
      launchpad_icon_<color>_round.png                 legacy round icon
      (mdpi 48, hdpi 72, xhdpi 96, xxhdpi 144, xxxhdpi 192)

Run: python3 scripts/generate-mark-assets.py [--check]
  --check verifies the green master against the approved v20-A
  composite in the logo record instead of writing outputs.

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
    REPO_ID, "android", "launchpad", "src", "main", "res"
)
ANDROID_DRAWABLE = os.path.join(ANDROID_RES, "drawable-nodpi")

CANVAS = 1080
# Legacy (pre-adaptive) launcher icon sizes per density bucket.
LEGACY_DENSITIES = [
    ("mdpi", 48),
    ("hdpi", 72),
    ("xhdpi", 96),
    ("xxhdpi", 144),
    ("xxxhdpi", 192),
]

# color -> (foreground target, background target). A float is a target hue
# in degrees; "identity" leaves the layer untouched (cyan is the original
# art: foreground at 182.8 deg on the unrotated blue CRT background);
# None desaturates (white).
COLORWAYS = [
    ("green", "identity", 135.0),
    ("cyan", 182.8, "identity"),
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
    fg_src = Image.open(os.path.join(SRC, "foreground.png")).convert("RGBA")
    assert fg_src.size == (CANVAS, CANVAS), f"foreground source {fg_src.size}"
    bg_src = load_layer(os.path.join(SRC, "background.png"))
    fg_rgba = np.asarray(fg_src, dtype=np.float64) / 255.0
    return fg_rgba, bg_src


def composite(fg_rgba, bg_rgb):
    """Composite the foreground layer over the background (geometry is
    baked into the foreground layer)."""
    a = fg_rgba[..., 3:4]
    return fg_rgba[..., :3] * a + bg_rgb * (1.0 - a)


def fg_layer_image(fg_rgba):
    return Image.fromarray(
        (np.clip(fg_rgba, 0.0, 1.0) * 255.0 + 0.5).astype(np.uint8), "RGBA"
    )


def monochrome_image(fg_rgba):
    """Authored themed-icon layer: white glyph silhouette from the
    foreground alpha (smoothstep keeps anti-aliased edges; the glow,
    whose alpha is low, drops out)."""
    alpha = fg_rgba[..., 3]
    t = np.clip((alpha - 0.35) / 0.30, 0.0, 1.0)
    smooth = t * t * (3.0 - 2.0 * t)
    out = np.zeros((CANVAS, CANVAS, 4), dtype=np.float64)
    out[..., :3] = 1.0
    out[..., 3] = smooth
    return Image.fromarray((out * 255.0 + 0.5).astype(np.uint8), "RGBA")


def round_icon_image(comp_img, size):
    """Legacy round icon: composite under a circular mask."""
    img = comp_img.resize((size, size), Image.LANCZOS).convert("RGBA")
    yy, xx = np.mgrid[0:size, 0:size]
    r = size / 2.0
    dist = np.sqrt((xx + 0.5 - r) ** 2 + (yy + 0.5 - r) ** 2)
    mask = np.clip(r - dist + 0.5, 0.0, 1.0)
    arr = np.asarray(img, dtype=np.float64) / 255.0
    arr[..., 3] = mask
    return Image.fromarray((arr * 255.0 + 0.5).astype(np.uint8), "RGBA")


def splash_image(comp_img, bg_img):
    """Full-page boot splash: composite centered on its CRT background
    extended to portrait, feathered seam (mirrors the PM generator)."""
    W, H = 1080, 2400
    from PIL import ImageFilter
    blurred = comp_img.filter(ImageFilter.GaussianBlur(80)).point(lambda v: int(v * 0.5))
    back = blurred.resize((H, H), Image.LANCZOS).crop(((H - W) // 2, 0, (H + W) // 2, H))
    fg = comp_img.resize((1080, 1080), Image.LANCZOS).convert("RGBA")
    alpha = np.full((1080, 1080), 255, np.float32)
    feather = 320
    ramp = np.linspace(0, 1, feather, dtype=np.float32)
    alpha[:feather] *= ramp[:, None]
    alpha[-feather:] *= ramp[::-1][:, None]
    fg.putalpha(Image.fromarray(alpha.astype(np.uint8)))
    out = back.convert("RGBA")
    out.alpha_composite(fg, (0, (H - 1080) // 2))
    return out.convert("RGB")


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
        if isinstance(fg_target, float) or isinstance(bg_target, float):
            for layer, layer_arr, target in (
                ("foreground", fg_c[..., :3], fg_target),
                ("background", bg_c, bg_target),
            ):
                if not isinstance(target, float):
                    continue
                got = dominant_hue(layer_arr)
                err = abs((got - target + 180.0) % 360.0 - 180.0)
                assert err <= 1.0, f"{name}: {layer} dominant hue {got:.2f}, target {target}"
            print(f"{name}: layer hues on target (fg {fg_target}, bg {bg_target})")
        elif fg_target is None:
            _, sat, _ = rgb_to_hsv(comp)
            print(f"{name}: max saturation {float(sat.max()):.4f} (desaturated)")

    if check:
        logos = os.environ.get("ID_LOGO_RECORD", "")
        ref = load_layer(os.path.join(logos, "id-iD-v20-a-below-tight.png"))
        diff = float(np.abs(masters["green"][2] - ref).mean()) * 255.0
        print(f"green: mean |diff| vs approved v20-A composite {diff:.3f} / 255")
        assert diff < 1.0, "green master diverges from the approved v20-A art"
        print("CHECK PASS: green master matches the approved v20-A composite")
        return

    os.makedirs(WEB_ASSETS, exist_ok=True)
    os.makedirs(ANDROID_DRAWABLE, exist_ok=True)
    monochrome_image(fg_rgba).resize((432, 432), Image.LANCZOS).save(
        os.path.join(ANDROID_DRAWABLE, "mark_monochrome.png")
    )
    print("monochrome: themed-icon layer written")
    for name, (fg_c, bg_c, comp) in masters.items():
        comp_img = to_img(comp)
        comp_img.resize((512, 512), Image.LANCZOS).save(
            os.path.join(WEB_ASSETS, f"mark-{name}.png")
        )
        comp_img.resize((432, 432), Image.LANCZOS).save(
            os.path.join(ANDROID_DRAWABLE, f"mark_{name}.png")
        )
        fg_layer_image(fg_c).resize((432, 432), Image.LANCZOS).save(
            os.path.join(ANDROID_DRAWABLE, f"mark_{name}_foreground.png")
        )
        to_img(bg_c).resize((432, 432), Image.LANCZOS).save(
            os.path.join(ANDROID_DRAWABLE, f"mark_{name}_background.png")
        )
        splash_image(comp_img, to_img(bg_c)).save(
            os.path.join(ANDROID_DRAWABLE, f"splash_{name}.jpg"), quality=88
        )
        for density, size in LEGACY_DENSITIES:
            bucket = os.path.join(ANDROID_RES, f"mipmap-{density}")
            os.makedirs(bucket, exist_ok=True)
            comp_img.resize((size, size), Image.LANCZOS).save(
                os.path.join(bucket, f"launchpad_icon_{name}.png")
            )
            round_icon_image(comp_img, size).save(
                os.path.join(bucket, f"launchpad_icon_{name}_round.png")
            )
        print(f"{name}: assets written")
    print(f"default colorway: {DEFAULT}")


if __name__ == "__main__":
    main()
