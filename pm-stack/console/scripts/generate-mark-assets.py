#!/usr/bin/env python3
"""Generate the eight PM mark colorways as app assets (like iD).

Source (committed): mark-source/composite.png -- the approved final art
1080x1080: LS90 ADD shape with boxy p (p straight, bottom out +30,
new upper point gap25 to M, top-right out +60; M REF), wide bright
distance glow, strong centered bubble glass, scan light, fringe heavy,
P3 phosphor amber (Drew 2027-01-02, v51 top-out 60). Amber/orange is
PM's default colorway.

Method (iD v16 construction): each colorway rotates hue in float HSV
(saturation/value untouched) from amber 34deg to the target hue; white
desaturates. Value channel identical across colorways (asserted).
Launcher treatment: composite scaled 0.680 over its own blurred,
darkened background (the v37-v44 measured fit, 0.00% worst-case mask
clipping). Monochrome layer authored from glyph luminance smoothstep.

Outputs:
  android/app/src/twa/res/drawable-nodpi/mark_<color>.png        432 composite
  .../splash_<color>.jpg                                         1080x2400 full-page boot splash
  .../mark_<color>_foreground.png / _background.png              adaptive layers
  .../mark_monochrome.png                                        themed icon
  android/app/src/twa/res/mipmap-<density>/ic_launcher_<color>.png (+_round)
  android/app/src/twa/res/mipmap-anydpi-v26/ic_launcher_<color>.xml (+_round)
  ../aggregator/src/assets/icons/{icon-192,icon-512,icon-maskable-512,
                                  apple-touch-icon}.png          web (amber)
  public/mark-<color>.png                                        web composite 512

Run: python3 scripts/generate-mark-assets.py [--check]
--check re-derives and compares byte-for-byte instead of writing.
"""

import os
import sys

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

HERE = os.path.dirname(os.path.abspath(__file__))
CONSOLE = os.path.dirname(HERE)
SRC = os.path.join(CONSOLE, "mark-source", "composite.png")
RES = os.path.join(CONSOLE, "android", "app", "src", "twa", "res")
WEB_ICONS = os.path.join(CONSOLE, "..", "aggregator", "src", "assets", "icons")
PUBLIC = os.path.join(CONSOLE, "public")

# Same hues as the iD set; orange (amber) is PM's default identity.
COLORWAYS = [
    ("orange", 34.0),
    ("green", 135.0),
    ("cyan", 182.8),
    ("purple", 275.0),
    ("red", 355.0),
    ("yellow", 55.0),
    ("pink", 330.0),
    ("white", None),
]
DEFAULT = "orange"
LEGACY = [("mdpi", 48), ("hdpi", 72), ("xhdpi", 96), ("xxhdpi", 144), ("xxxhdpi", 192)]


def rotate(arr, target):
    """arr float RGB [0,1]; rotate hue so 34deg lands on target (None=white)."""
    mx, mn = arr.max(-1), arr.min(-1)
    chroma = mx - mn
    r, g, b = arr[..., 0], arr[..., 1], arr[..., 2]
    hue = np.zeros_like(mx)
    nz = chroma > 1e-12
    m = nz & (mx == r)
    hue[m] = (60 * ((g - b)[m] / chroma[m]) + 360) % 360
    m = nz & (mx == g)
    hue[m] = 60 * ((b - r)[m] / chroma[m]) + 120
    m = nz & (mx == b)
    hue[m] = 60 * ((r - g)[m] / chroma[m]) + 240
    sat = np.where(mx > 1e-12, chroma / np.maximum(mx, 1e-12), 0)
    if target is None:
        sat = np.zeros_like(sat)
    else:
        hue = (hue + (target - 34.0)) % 360
    c = mx * sat
    x = c * (1 - np.abs((hue / 60) % 2 - 1))
    z = np.zeros_like(c)
    seg = (hue // 60).astype(int) % 6
    rgb = np.stack(
        [
            np.choose(seg, [c, x, z, z, x, c]),
            np.choose(seg, [x, c, c, x, z, z]),
            np.choose(seg, [z, z, x, c, c, x]),
        ],
        -1,
    )
    return rgb + (mx - c)[..., None]


def launcher(comp):
    """Scaled 0.680 over blurred darkened self (measured launcher fit)."""
    bg = comp.filter(ImageFilter.GaussianBlur(80)).point(lambda v: int(v * 0.5))
    a = np.asarray(comp).astype(float)
    alpha = np.clip((a.max(axis=2) - 10) / 170.0, 0, 1)
    fg = Image.fromarray(np.dstack([a, alpha * 255]).astype(np.uint8), "RGBA")
    n = round(1080 * 0.680)
    fg = fg.resize((n, n), Image.LANCZOS)
    out = bg.convert("RGBA")
    out.alpha_composite(fg, ((1080 - n) // 2, (1080 - n) // 2))
    return out.convert("RGB"), fg, bg


def splash(comp, bg):
    """Full-page boot splash: composite centered on its own blurred,
    darkened background extended to portrait; feathered seam."""
    W, H = 1080, 2400
    back = bg.resize((H, H), Image.LANCZOS).crop(((H - W) // 2, 0, (H + W) // 2, H))
    fg = comp.convert("RGBA")
    alpha = np.full((1080, 1080), 255, np.float32)
    feather = 320
    ramp = np.linspace(0, 1, feather, dtype=np.float32)
    alpha[:feather] *= ramp[:, None]
    alpha[-feather:] *= ramp[::-1][:, None]
    fg.putalpha(Image.fromarray(alpha.astype(np.uint8)))
    out = back.convert("RGBA")
    out.alpha_composite(fg, (0, (H - 1080) // 2))
    return out.convert("RGB")


def round_mask(img):
    s = img.size[0]
    a = Image.new("L", (s * 4, s * 4), 0)
    ImageDraw.Draw(a).ellipse([0, 0, s * 4 - 1, s * 4 - 1], fill=255)
    out = img.convert("RGBA")
    out.putalpha(a.resize((s, s), Image.LANCZOS))
    return out


ADAPTIVE = """<?xml version="1.0" encoding="utf-8"?>
<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">
    <background android:drawable="@drawable/mark_{c}_background" />
    <foreground android:drawable="@drawable/mark_{c}_foreground" />
    <monochrome android:drawable="@drawable/mark_monochrome" />
</adaptive-icon>
"""


def outputs():
    src = Image.open(SRC).convert("RGB")
    assert src.size == (1080, 1080), src.size
    base = np.asarray(src).astype(np.float32) / 255.0
    files = {}
    for name, target in COLORWAYS:
        arr = base if target == 34.0 else rotate(base, target)
        # Oracle: value channel identical to the amber master.
        assert np.abs(arr.max(-1) - base.max(-1)).max() < 1e-5, name
        comp = Image.fromarray((np.clip(arr, 0, 1) * 255).round().astype(np.uint8))
        launch, fg, bg = launcher(comp)
        d = os.path.join(RES, "drawable-nodpi")
        files[os.path.join(d, f"mark_{name}.png")] = launch.resize(
            (432, 432), Image.LANCZOS
        )
        fg432 = Image.new("RGBA", (432, 432), (0, 0, 0, 0))
        fgs = fg.resize((round(432 * 0.680),) * 2, Image.LANCZOS)
        fg432.alpha_composite(fgs, ((432 - fgs.size[0]) // 2,) * 2)
        files[os.path.join(d, f"mark_{name}_foreground.png")] = fg432
        files[os.path.join(d, f"mark_{name}_background.png")] = bg.resize(
            (432, 432), Image.LANCZOS
        )
        files[os.path.join(d, f"splash_{name}.jpg")] = splash(comp, bg)
        for density, px in LEGACY:
            m = os.path.join(RES, f"mipmap-{density}")
            files[os.path.join(m, f"ic_launcher_{name}.png")] = launch.resize(
                (px, px), Image.LANCZOS
            )
            files[os.path.join(m, f"ic_launcher_{name}_round.png")] = round_mask(
                launch.resize((px, px), Image.LANCZOS)
            )
        files[os.path.join(PUBLIC, f"mark-{name}.png")] = comp.resize(
            (512, 512), Image.LANCZOS
        )
        if name == DEFAULT:
            launch512 = launch.resize((512, 512), Image.LANCZOS)
            files[os.path.join(WEB_ICONS, "icon-512.png")] = launch512
            files[os.path.join(WEB_ICONS, "icon-maskable-512.png")] = launch512
            files[os.path.join(WEB_ICONS, "icon-192.png")] = launch.resize(
                (192, 192), Image.LANCZOS
            )
            files[os.path.join(WEB_ICONS, "apple-touch-icon.png")] = launch.resize(
                (180, 180), Image.LANCZOS
            )
    # Monochrome: glyph silhouette from luminance, white on transparent.
    lum = base.max(-1)
    t = np.clip((lum - 0.45) / 0.35, 0, 1)
    alpha = (t * t * (3 - 2 * t) * 255).astype(np.uint8)
    mono = np.dstack([np.full_like(alpha, 255)] * 3 + [alpha])
    mono_img = Image.fromarray(mono, "RGBA").resize((432, 432), Image.LANCZOS)
    # Scale into adaptive safe zone like the foreground.
    canvas = Image.new("RGBA", (432, 432), (0, 0, 0, 0))
    ms = mono_img.resize((round(432 * 0.680),) * 2, Image.LANCZOS)
    canvas.alpha_composite(ms, ((432 - ms.size[0]) // 2,) * 2)
    files[os.path.join(RES, "drawable-nodpi", "mark_monochrome.png")] = canvas
    return files


def main():
    check = sys.argv[1:] == ["--check"]
    if sys.argv[1:] not in ([], ["--check"]):
        print("usage: generate-mark-assets.py [--check]", file=sys.stderr)
        return 2
    import io

    bad = 0
    for path, img in sorted(outputs().items()):
        buf = io.BytesIO()
        if path.endswith(".jpg"):
            img.convert("RGB").save(buf, "JPEG", quality=88)
        else:
            img.save(buf, "PNG")
        if check:
            old = open(path, "rb").read() if os.path.exists(path) else b""
            if old != buf.getvalue():
                print("drift:", os.path.relpath(path, CONSOLE))
                bad += 1
        else:
            os.makedirs(os.path.dirname(path), exist_ok=True)
            open(path, "wb").write(buf.getvalue())
    for name, _ in COLORWAYS:
        for suffix in ("", "_round"):
            p = os.path.join(
                RES, "mipmap-anydpi-v26", f"ic_launcher_{name}{suffix}.xml"
            )
            text = ADAPTIVE.format(c=name)
            if check:
                if not os.path.exists(p) or open(p).read() != text:
                    print("drift:", os.path.relpath(p, CONSOLE))
                    bad += 1
            else:
                os.makedirs(os.path.dirname(p), exist_ok=True)
                open(p, "w").write(text)
    print("check failed" if bad else ("check ok" if check else "generated"))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
