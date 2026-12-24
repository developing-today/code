#!/usr/bin/env python3
"""Presenter parity core (developing-today/code#22770).

A message-driven Study Cards presenter model, independent of any GUI
family: a retained control tree is a pure function of state, and every
host action arrives as a message. The answer stays hidden until an
explicit reveal; repeated redraws and duplicate UI callbacks never
produce a duplicate grade. Two presenter families fed the same action
stream must agree on the public deck and the personal schedule — that
agreement is what a second GUI family (Iced, Slint) has to preserve.
"""

from __future__ import annotations

from dataclasses import dataclass, field

ACTIONS = ("select", "reveal", "miss", "save", "close", "restore", "next-day")


@dataclass(frozen=True)
class Card:
    card_id: str
    prompt: str
    answer: str


@dataclass
class Presenter:
    """One presenter family. `family` names the host; logic is shared."""

    family: str
    deck: tuple[Card, ...]
    selected: str | None = None
    revealed: bool = False
    schedule: dict[str, int] = field(default_factory=dict)  # card -> due day
    day: int = 0
    closed: bool = False
    _graded: set[tuple[str, int]] = field(default_factory=set)  # (card, day)
    _saved: dict | None = None

    def view(self) -> dict:
        """Retained control tree as data. Redraws are pure: no side effects."""
        card = next((c for c in self.deck if c.card_id == self.selected), None)
        return {
            "family": self.family,
            "prompt": card.prompt if card else None,
            "answer": card.answer if (card and self.revealed) else None,
            "due": sorted(k for k, d in self.schedule.items() if d <= self.day),
        }

    def message(self, action: str, arg: str | None = None) -> None:
        if action not in ACTIONS:
            raise ValueError(f"unknown action {action!r}")
        if self.closed and action != "restore":
            return  # duplicate callbacks after close are inert
        if action == "select":
            if arg not in {c.card_id for c in self.deck}:
                raise ValueError("select of unknown card")
            if arg != self.selected:
                self.selected = arg
                self.revealed = False
        elif action == "reveal":
            if self.selected is not None:
                self.revealed = True
        elif action == "miss":
            self._grade(missed=True)
        elif action == "save":
            self._saved = {
                "selected": self.selected,
                "revealed": self.revealed,
                "schedule": dict(self.schedule),
                "day": self.day,
                "graded": set(self._graded),
            }
        elif action == "close":
            self.closed = True
        elif action == "restore":
            if self._saved is None:
                raise ValueError("restore without save")
            self.selected = self._saved["selected"]
            self.revealed = self._saved["revealed"]
            self.schedule = dict(self._saved["schedule"])
            self.day = self._saved["day"]
            self._graded = set(self._saved["graded"])
            self.closed = False
        elif action == "next-day":
            self.day += 1
            self.revealed = False

    def _grade(self, *, missed: bool) -> None:
        if self.selected is None or not self.revealed:
            return  # grading an unrevealed card is a duplicate-callback no-op
        key = (self.selected, self.day)
        if key in self._graded:
            return  # one grade per card per day, however many callbacks fire
        self._graded.add(key)
        self.schedule[self.selected] = self.day + (1 if missed else 3)


def run_stream(
    family: str, deck: tuple[Card, ...], stream: list[tuple[str, str | None]]
) -> Presenter:
    p = Presenter(family, deck)
    for action, arg in stream:
        p.message(action, arg)
        p.view()  # redraw after every message, as a retained host would
    return p


def parity(deck: tuple[Card, ...], stream: list[tuple[str, str | None]]) -> bool:
    """Two families, one stream: public deck + personal schedule must agree."""
    a = run_stream("iced-like", deck, stream)
    b = run_stream("slint-like", deck, stream)
    va, vb = a.view(), b.view()
    return (
        va["prompt"] == vb["prompt"]
        and va["answer"] == vb["answer"]
        and va["due"] == vb["due"]
        and a.schedule == b.schedule
    )


def _self_check() -> None:
    deck = (Card("c1", "2+2?", "4"), Card("c2", "3+3?", "6"))
    stream = [
        ("select", "c1"),
        ("reveal", None),
        ("miss", None),
        ("miss", None),
        ("save", None),
        ("close", None),
        ("restore", None),
        ("next-day", None),
    ]
    p = run_stream("iced-like", deck, stream)
    assert p.schedule == {"c1": 1}  # duplicate miss graded once
    assert p.view()["answer"] is None  # next-day hides again
    assert parity(deck, stream)
    print("presenter_parity self-check ok")


if __name__ == "__main__":
    _self_check()
