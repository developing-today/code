#!/usr/bin/env python3
"""Declarative audio primitives core (#22031 slice).

Pure validation + deterministic degradation for the five Ui.roc audio
primitives (audio-cue, music-score, ambient-loop, spatial-source,
speech-utterance) across web / native / terminal / transcript surfaces.
Rendering engines stay on the umbrella; every primitive must carry a
caption so no surface ever degrades to silence without a text equivalent.
"""

from __future__ import annotations

import json
import math
import sys

KINDS = (
    "audio-cue",
    "music-score",
    "ambient-loop",
    "spatial-source",
    "speech-utterance",
)
SCORE_FORMATS = ("midi", "xm", "mml", "blob")
SURFACES = ("web", "native", "terminal", "transcript")
MAX_COORD = 1000.0


def _gain(node: dict) -> float:
    g = node.get("gain", 1.0)
    if isinstance(g, bool) or not isinstance(g, (int, float)) or math.isnan(g):
        raise ValueError("gain must be a number")
    return max(0.0, min(1.0, float(g)))


def validate(node: dict) -> dict:
    """Return a normalized copy or raise ValueError with the named refusal."""
    if not isinstance(node, dict):
        raise ValueError("node must be an object")
    kind = node.get("kind")
    if kind not in KINDS:
        raise ValueError(f"unknown audio primitive: {kind!r}")
    caption = node.get("caption")
    if not isinstance(caption, str) or not caption.strip():
        raise ValueError("caption required (no silent degradation)")
    out = {"kind": kind, "caption": caption.strip(), "gain": _gain(node)}
    if kind == "music-score":
        fmt = node.get("format")
        if fmt not in SCORE_FORMATS:
            raise ValueError(f"score format must be one of {SCORE_FORMATS}")
        out["format"] = fmt
        if fmt == "blob" and not node.get("digest"):
            raise ValueError("blob score requires a content digest")
        out["digest"] = node.get("digest")
    elif kind == "spatial-source":
        pos = node.get("position")
        if (
            not isinstance(pos, (list, tuple))
            or len(pos) != 3
            or any(
                isinstance(c, bool)
                or not isinstance(c, (int, float))
                or math.isnan(c)
                or abs(c) > MAX_COORD
                for c in pos
            )
        ):
            raise ValueError("position must be [x, y, z] within bounds")
        out["position"] = [float(c) for c in pos]
    elif kind == "speech-utterance":
        text = node.get("text")
        if not isinstance(text, str) or not text.strip():
            raise ValueError("speech-utterance requires text")
        out["text"] = text.strip()
        out["lang"] = node.get("lang") or "und"
    elif kind == "ambient-loop":
        fade = node.get("fade_ms", 0)
        if isinstance(fade, bool) or not isinstance(fade, int) or fade < 0:
            raise ValueError("fade_ms must be a non-negative integer")
        out["fade_ms"] = fade
    return out


def pan(position: list) -> float:
    """Stereo pan in [-1, 1] from x, attenuated by distance in the xz plane."""
    x, _y, z = position
    dist = math.hypot(x, z)
    if dist == 0:
        return 0.0
    return round(max(-1.0, min(1.0, x / dist)), 6)


def degrade(node: dict, surface: str) -> dict:
    """Deterministic per-surface plan; caption survives on every surface."""
    if surface not in SURFACES:
        raise ValueError(f"unknown surface: {surface!r}")
    n = validate(node)
    base = {"kind": n["kind"], "caption": n["caption"], "surface": surface}
    if surface == "transcript":
        line = n["text"] if n["kind"] == "speech-utterance" else f"[{n['caption']}]"
        return {**base, "mode": "transcript", "line": line}
    if surface == "terminal":
        # BEL only for cues; everything else is caption-only, never a beep storm.
        return {**base, "mode": "caption", "bell": n["kind"] == "audio-cue"}
    plan = {
        **base,
        "mode": "webaudio" if surface == "web" else "native",
        "gain": n["gain"],
    }
    if n["kind"] == "spatial-source":
        plan["pan"] = pan(n["position"])
        plan["position"] = n["position"]
    if n["kind"] == "music-score":
        plan["format"] = n["format"]
    if n["kind"] == "speech-utterance":
        plan["text"] = n["text"]
        plan["lang"] = n["lang"]
    return plan


def self_check() -> dict:
    cue = {"kind": "audio-cue", "caption": "door chime"}
    assert degrade(cue, "terminal")["bell"] is True
    assert degrade(cue, "transcript")["line"] == "[door chime]"
    assert pan([3.0, 0.0, 4.0]) == 0.6
    try:
        validate({"kind": "audio-cue"})
    except ValueError:
        pass
    else:  # pragma: no cover
        raise AssertionError("caption-less cue accepted")
    return {"ok": True}


if __name__ == "__main__":
    print(json.dumps(self_check()))
    sys.exit(0)
