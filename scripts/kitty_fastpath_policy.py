#!/usr/bin/env python3
"""Kitty graphics fast-path transfer policy core (#21541).

Pure core for the ephemeral POSIX SHM (t=s) contract with its
mandatory immediate shm_unlink, dirty-rectangle a=f / composition
a=c bounds, DECRQM-gated synchronized output (CSI ? 2026), and
Kitty keyboard press/repeat/release (CSI > 3 u) event decoding.
No terminal I/O happens here; plans are validated, not sent.
"""

from __future__ import annotations

MAX_DIMENSION = 16384
MAX_SHM_BYTES = 64 * 1024 * 1024
KEY_EVENTS = {1: "press", 2: "repeat", 3: "release"}


class KittyError(ValueError):
    pass


def _dimension(value, name):
    if (
        not isinstance(value, int)
        or isinstance(value, bool)
        or not 1 <= value <= MAX_DIMENSION
    ):
        raise KittyError(f"{name} out of bound")
    return value


def shm_transfer_plan(name, width, height, bytes_per_pixel=4):
    """t=s plan: the name is unlinked immediately after open, so a
    crash never leaks a named segment; size is exact, bounded."""
    if (
        not isinstance(name, str)
        or not name.startswith("/")
        or name.count("/") != 1
        or len(name) < 2
        or any(c.isspace() for c in name)
    ):
        raise KittyError("shm name must be /<single-component>")
    width = _dimension(width, "width")
    height = _dimension(height, "height")
    if bytes_per_pixel not in (3, 4):
        raise KittyError("bytes_per_pixel must be 3 or 4")
    size = width * height * bytes_per_pixel
    if size > MAX_SHM_BYTES:
        raise KittyError("shm transfer exceeds bound; tile it")
    return {
        "medium": "s",
        "name": name,
        "size": size,
        "unlink": "immediate_after_open",
        "control": f"t=s,s={width},v={height}",
    }


def dirty_rect_plan(image_width, image_height, rect):
    """a=f dirty rectangle must lie wholly inside the image; an
    empty or overflowing rect is refused, never clipped silently."""
    image_width = _dimension(image_width, "image_width")
    image_height = _dimension(image_height, "image_height")
    if not isinstance(rect, dict):
        raise KittyError("rect must be an object")
    x, y = rect.get("x"), rect.get("y")
    w, h = rect.get("width"), rect.get("height")
    for value, name in ((x, "x"), (y, "y")):
        if not isinstance(value, int) or isinstance(value, bool) or value < 0:
            raise KittyError(f"{name} must be a non-negative integer")
    w = _dimension(w, "width")
    h = _dimension(h, "height")
    if x + w > image_width or y + h > image_height:
        raise KittyError("dirty rect overflows image")
    full = (x, y, w, h) == (0, 0, image_width, image_height)
    return {
        "action": "f",
        "x": x,
        "y": y,
        "width": w,
        "height": h,
        "full_frame": full,
        "control": f"a=f,x={x},y={y},w={w},h={h}",
    }


def sync_output_plan(decrqm_2026):
    """Synchronized output only when DECRQM reports mode 2026 set
    or resettable; unknown/unsupported terminals get plain output,
    never an assumed bracket."""
    if decrqm_2026 not in ("set", "reset", "unsupported", "unknown"):
        raise KittyError("unrecognised DECRQM state")
    if decrqm_2026 in ("set", "reset"):
        return {"sync": True, "begin": "\x1b[?2026h", "end": "\x1b[?2026l"}
    return {"sync": False, "begin": "", "end": "", "reason": f"mode 2026 {decrqm_2026}"}


def decode_key_event(codepoint, event_type=None, modifiers=1):
    """CSI > 3 u events: press is the default, repeat/release are
    distinct; a release for a key never pressed is the caller's
    state bug, surfaced here as an explicit kind, not dropped."""
    if (
        not isinstance(codepoint, int)
        or isinstance(codepoint, bool)
        or not 0 < codepoint <= 0x10FFFF
    ):
        raise KittyError("codepoint out of range")
    kind = KEY_EVENTS.get(event_type if event_type is not None else 1)
    if kind is None:
        raise KittyError("unknown key event type")
    if not isinstance(modifiers, int) or not 1 <= modifiers <= 256:
        raise KittyError("modifiers out of bound")
    return {"codepoint": codepoint, "kind": kind, "modifiers": modifiers - 1}


def _self_check():
    plan = shm_transfer_plan("/id-frame-1", 800, 600)
    assert plan["unlink"] == "immediate_after_open"
    assert plan["size"] == 800 * 600 * 4
    assert dirty_rect_plan(800, 600, {"x": 0, "y": 0, "width": 800, "height": 600})[
        "full_frame"
    ]
    assert sync_output_plan("unknown")["sync"] is False
    assert decode_key_event(97, 3)["kind"] == "release"
    print("kitty_fastpath_policy self-check ok")


if __name__ == "__main__":
    _self_check()
