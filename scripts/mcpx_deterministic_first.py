#!/usr/bin/env python3
"""mcpx deterministic-first ordering gate (code#1891 slice).

Pure core of the tracker's shaping finding: every AI-layer item has
a deterministic lower half that ships without a model and a
model-backed upper half that does not, and the deterministic half
is the larger share of the value.  So the order is: every
deterministic half first, then the provider-layer decision, then
the model halves.  Model work proposed while its own deterministic
half is pending is refused; search over a few hundred short
identifiers is deterministic work (tags + word-splitting), not a
model feature.
"""

from __future__ import annotations

from dataclasses import dataclass

PHASES = ("deterministic", "provider-decision", "model")


@dataclass(frozen=True)
class Item:
    name: str
    deterministic_done: bool
    has_model_half: bool = True
    is_provider_decision: bool = False


def phase_of(item: Item) -> str:
    if item.is_provider_decision:
        return "provider-decision"
    return "deterministic" if not item.deterministic_done else "model"


def order(items: list[Item]) -> list[str]:
    """Names in build order: deterministic halves, provider, model."""
    ranked = sorted(items, key=lambda i: PHASES.index(phase_of(i)))
    return [i.name for i in ranked]


def may_start(item: Item, proposed: str) -> dict:
    if proposed not in PHASES:
        raise ValueError(f"unknown phase {proposed!r}")
    if proposed == "model" and not item.deterministic_done:
        return {
            "allowed": False,
            "reason": f"{item.name}: deterministic half ships first; "
            "it is the larger share of the value",
        }
    if proposed == "model" and not item.has_model_half:
        return {
            "allowed": False,
            "reason": f"{item.name}: no model half; deterministic only",
        }
    return {"allowed": True, "reason": f"{item.name}: {proposed} phase is next"}


def summarize(items: list[Item]) -> dict:
    return {
        "deterministic_pending": [
            i.name for i in items if phase_of(i) == "deterministic"
        ],
        "provider_decision": [
            i.name for i in items if phase_of(i) == "provider-decision"
        ],
        "model_ready": [i.name for i in items if phase_of(i) == "model"],
        "order": order(items),
    }
