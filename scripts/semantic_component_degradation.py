#!/usr/bin/env python3
"""Semantic/2 component degradation policy (developing-today/code#21537).

Bounded slice: the deterministic degradation matrix for the 12 new
cross-platform component kinds across the 7 platform classes, with
mandatory ARIA semantics. Renderer/host wiring (Ui.roc,
WorldSurface::Semantic, id-render) stays with the umbrella; this
module is the policy oracle those renderers must satisfy:

- Every component carries mandatory ARIA semantics (role + accessible
  name); visual-only kinds additionally require a text alternative.
- Degradation is deterministic and never a silent drop: every
  platform rendering names what semantics are preserved and what
  fidelity is lost.
- Text-only platforms (plain stdio, Gopher, Telnet/SSH) always get a
  textual representation carrying the same data, not a placeholder.
"""

from __future__ import annotations

COMPONENTS = (
    "canvas",            # canvas / pixel-grid
    "selection-grid",    # selection-grid / board
    "tree",              # tree / outline
    "timeline",          # timeline / stream
    "diff",
    "progress",          # progress / meter
    "command-palette",
    "viewport-2d",       # viewport-2d / map
    "audio-cue",         # audio-cue / media-player
    "toast",             # toast / badge
    "rich-editor",
    "sparkline",         # sparkline / chart
)

PLATFORMS = (
    "web",
    "wasm",
    "kitty-tui",
    "stdio",
    "gemini",
    "gopher",
    "telnet-ssh",
)

TEXT_ONLY = frozenset({"stdio", "gopher", "telnet-ssh"})

# Mandatory ARIA role per component kind.
ARIA_ROLES = {
    "canvas": "img",
    "selection-grid": "grid",
    "tree": "tree",
    "timeline": "feed",
    "diff": "document",
    "progress": "progressbar",
    "command-palette": "combobox",
    "viewport-2d": "application",
    "audio-cue": "status",
    "toast": "status",
    "rich-editor": "textbox",
    "sparkline": "img",
}

# Kinds whose information is visual/auditory first: a text alternative
# carrying the same data is mandatory on every platform.
TEXT_ALTERNATIVE_REQUIRED = frozenset(
    {"canvas", "viewport-2d", "sparkline", "audio-cue"})

# Deterministic textual representation per kind on text-only platforms.
TEXT_FORM = {
    "canvas": "pixel-grid as rows of cell values with coordinates",
    "selection-grid": "list of cells with coordinates and selected state",
    "tree": "indented outline with expanded/collapsed state",
    "timeline": "chronological list of entries with timestamps",
    "diff": "unified diff text with added/removed markers",
    "progress": "numeric value, minimum, maximum and percent",
    "command-palette": "filterable numbered command list",
    "viewport-2d": "object list with coordinates and viewport bounds",
    "audio-cue": "named cue text with urgency",
    "toast": "inline status line with severity",
    "rich-editor": "plain-text editor with formatting loss named",
    "sparkline": "data table of values with axis labels and units",
}

# Fidelity lost when degrading to the textual form (named, never silent).
TEXT_LOSS = {
    "canvas": ("pixel rendering",),
    "selection-grid": ("spatial layout",),
    "tree": ("graphical connectors",),
    "timeline": ("visual stream layout",),
    "diff": ("side-by-side layout", "syntax colour"),
    "progress": ("bar rendering",),
    "command-palette": ("overlay presentation",),
    "viewport-2d": ("spatial rendering", "pan/zoom gestures"),
    "audio-cue": ("sound",),
    "toast": ("transient overlay",),
    "rich-editor": ("rich formatting", "inline media"),
    "sparkline": ("chart rendering",),
}


def validate_component(kind: str, aria_role: str = "",
                       accessible_name: str = "",
                       text_alternative: str = "") -> tuple:
    """Return a tuple of findings; empty means the component is valid."""
    findings = []
    if kind not in COMPONENTS:
        return (f"unknown_component:{kind}",)
    if aria_role != ARIA_ROLES[kind]:
        findings.append(
            f"aria_role_mismatch:{kind}:expected {ARIA_ROLES[kind]}")
    if not accessible_name.strip():
        findings.append(f"accessible_name_required:{kind}")
    if kind in TEXT_ALTERNATIVE_REQUIRED and not text_alternative.strip():
        findings.append(f"text_alternative_required:{kind}")
    return tuple(findings)


def degrade(kind: str, platform: str) -> dict:
    """Deterministic degradation verdict for one kind on one platform."""
    if kind not in COMPONENTS:
        raise ValueError(f"unknown component: {kind}")
    if platform not in PLATFORMS:
        raise ValueError(f"unknown platform: {platform}")
    if platform in TEXT_ONLY:
        return {
            "kind": kind,
            "platform": platform,
            "representation": "text",
            "form": TEXT_FORM[kind],
            "aria_role": ARIA_ROLES[kind],
            "preserved": ("data", "accessible_name", "state"),
            "lost": TEXT_LOSS[kind],
            "silent_drop": False,
        }
    if platform == "gemini":
        # Gemtext: links/headings/text only; interactive kinds become
        # linked lists, media kinds become described links.
        return {
            "kind": kind,
            "platform": platform,
            "representation": "gemtext",
            "form": TEXT_FORM[kind],
            "aria_role": ARIA_ROLES[kind],
            "preserved": ("data", "accessible_name", "state"),
            "lost": TEXT_LOSS[kind] + ("direct interaction",),
            "silent_drop": False,
        }
    # web / wasm / kitty-tui render natively with full semantics.
    return {
        "kind": kind,
        "platform": platform,
        "representation": "native",
        "form": kind,
        "aria_role": ARIA_ROLES[kind],
        "preserved": ("data", "accessible_name", "state", "interaction"),
        "lost": (),
        "silent_drop": False,
    }


def degradation_matrix() -> dict:
    """The full 12x7 matrix; completeness is itself a checked property."""
    return {(kind, platform): degrade(kind, platform)
            for kind in COMPONENTS for platform in PLATFORMS}


def matrix_findings(matrix: dict) -> tuple:
    findings = []
    for kind in COMPONENTS:
        for platform in PLATFORMS:
            cell = matrix.get((kind, platform))
            if cell is None:
                findings.append(f"missing_cell:{kind}:{platform}")
                continue
            if cell.get("silent_drop"):
                findings.append(f"silent_drop:{kind}:{platform}")
            if not cell.get("form"):
                findings.append(f"empty_form:{kind}:{platform}")
            if cell.get("aria_role") != ARIA_ROLES[kind]:
                findings.append(f"aria_role_lost:{kind}:{platform}")
            if platform in TEXT_ONLY and cell.get("representation") != "text":
                findings.append(f"text_platform_not_text:{kind}:{platform}")
    return tuple(findings)


def _self_check() -> None:
    assert matrix_findings(degradation_matrix()) == ()
    assert validate_component("sparkline", "img", "CPU", "table") == ()
    print("semantic_component_degradation self-check ok")


if __name__ == "__main__":
    _self_check()
