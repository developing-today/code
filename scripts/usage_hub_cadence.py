#!/usr/bin/env python3
"""Usage-hub console-read cadence gate (code#1047 slice).

Pure core of the cadence ruling recorded on #1047: stewardship checks
staleness hourly and flags any card past its cadence; a full
console-read refresh is DAILY; an immediate re-read fires on a wall
hit or at >=85% of a window; the measurement gate needs a
<=60-minute-old read before it may place work on a card.  Live
collectors and the console reads themselves stay with the umbrella;
this module only decides, from a card's last-read age and usage,
what is due -- and it never calls a stale card placement-ready.
"""

from __future__ import annotations

from dataclasses import dataclass

DAILY_MINUTES = 24 * 60
GATE_MAX_AGE_MINUTES = 60
IMMEDIATE_PERCENT = 85.0


@dataclass(frozen=True)
class Card:
    name: str
    age_minutes: float
    percent_used: float | None = None
    wall_hit: bool = False
    live_meter: bool = False

    def __post_init__(self) -> None:
        if not self.name:
            raise ValueError("card needs a name")
        if self.age_minutes < 0:
            raise ValueError(f"{self.name}: negative read age")
        if self.percent_used is not None and not 0.0 <= self.percent_used <= 100.0:
            raise ValueError(f"{self.name}: percent_used out of range")


def classify(card: Card) -> dict:
    """Return the cadence verdict for one hub card."""
    immediate = card.wall_hit or (
        card.percent_used is not None and card.percent_used >= IMMEDIATE_PERCENT
    )
    stale = card.age_minutes > DAILY_MINUTES
    gate_ready = card.age_minutes <= GATE_MAX_AGE_MINUTES
    actions: list[str] = []
    if immediate:
        actions.append("immediate-reread")
    if stale:
        actions.append("daily-refresh-due")
        actions.append("flag-stale")
    if not gate_ready:
        actions.append("reread-before-placement")
    return {
        "name": card.name,
        "immediate_reread": immediate,
        "stale": stale,
        "gate_ready": gate_ready,
        # A card with no live meter renders a dated manual read; that
        # is disclosed, never presented as a live figure.
        "source": "live-meter" if card.live_meter else "dated-manual-read",
        "actions": actions,
    }


def summarize(cards: list[Card]) -> dict:
    verdicts = [classify(c) for c in cards]
    return {
        "cards": len(verdicts),
        "immediate": [v["name"] for v in verdicts if v["immediate_reread"]],
        "stale": [v["name"] for v in verdicts if v["stale"]],
        "gate_ready": [v["name"] for v in verdicts if v["gate_ready"]],
        "manual_only": [v["name"] for v in verdicts if v["source"] != "live-meter"],
    }
