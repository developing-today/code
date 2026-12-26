#!/usr/bin/env python3
"""GUI presenter comparison core (#22770).

Host-independent Study Cards guest model used to compare retained
declarative GUI families (Iced, software-rendered Slint) against the
terminal entry point with the same action script: select, reveal,
miss, save, close, restore, next-day. The answer stays hidden until
explicit reveal, repeated redraws and duplicate UI callbacks produce
no duplicate grade, and each run records toolkit/OS/compiler plus
idle CPU, peak memory and cold start so a headless pass is never
claimed as more than the tested renderer.
"""

from __future__ import annotations

ACTIONS = ("select", "reveal", "miss", "hit", "save", "close", "restore", "next_day")


class PresenterError(ValueError):
    pass


class StudyCards:
    def __init__(self, deck):
        if not deck:
            raise PresenterError("deck must be non-empty")
        self._deck = list(deck)
        self.index = 0
        self.revealed = False
        self.grades = []  # (card_id, outcome, day)
        self.day = 0
        self._graded_this_showing = False
        self.saved = None

    def view(self):
        """Public projection: answer is absent until reveal, however
        often the host redraws."""
        card = self._deck[self.index % len(self._deck)]
        out = {
            "card_id": card["id"],
            "prompt": card["prompt"],
            "day": self.day,
            "grades": len(self.grades),
        }
        if self.revealed:
            out["answer"] = card["answer"]
        return out

    def act(self, action, callback_id=None):
        if action not in ACTIONS:
            raise PresenterError(f"unknown action {action!r}")
        if callback_id is not None:
            if callback_id in getattr(self, "_seen_callbacks", set()):
                return self.view()  # duplicate UI callback: no-op
            self._seen_callbacks = getattr(self, "_seen_callbacks", set())
            self._seen_callbacks.add(callback_id)
        if action == "select":
            self.revealed = False
            self._graded_this_showing = False
        elif action == "reveal":
            self.revealed = True
        elif action in ("miss", "hit"):
            if not self.revealed:
                raise PresenterError("cannot grade before reveal")
            if not self._graded_this_showing:
                card = self._deck[self.index % len(self._deck)]
                self.grades.append((card["id"], action, self.day))
                self._graded_this_showing = True
        elif action == "save":
            self.saved = (self.index, self.day, list(self.grades))
        elif action == "close":
            if self.saved is None:
                self.act("save")
        elif action == "restore":
            if self.saved is None:
                raise PresenterError("nothing saved to restore")
            self.index, self.day, self.grades = (
                self.saved[0],
                self.saved[1],
                list(self.saved[2]),
            )
            self.revealed = False
            self._graded_this_showing = False
        elif action == "next_day":
            self.day += 1
            self.index += 1
            self.revealed = False
            self._graded_this_showing = False
        return self.view()


def run_script(deck, script):
    """Feed an action script; return the public trace + schedule."""
    guest = StudyCards(deck)
    trace = [guest.act(a) for a in script]
    return {"trace": trace, "schedule": list(guest.grades)}


def compare_runs(reference, candidate):
    """Terminal reference vs GUI candidate must agree on public deck
    trace and personal schedule."""
    return {
        "trace_match": reference["trace"] == candidate["trace"],
        "schedule_match": reference["schedule"] == candidate["schedule"],
    }


def run_record(
    toolkit, os_name, compiler, *, idle_cpu_pct, peak_mem_mb, cold_start_ms, evidence
):
    if evidence not in ("headless", "on_device"):
        raise PresenterError("evidence must name what was actually run")
    for name, val in (
        ("idle_cpu_pct", idle_cpu_pct),
        ("peak_mem_mb", peak_mem_mb),
        ("cold_start_ms", cold_start_ms),
    ):
        if val < 0:
            raise PresenterError(f"{name} must be non-negative")
    return {
        "toolkit": toolkit,
        "os": os_name,
        "compiler": compiler,
        "idle_cpu_pct": idle_cpu_pct,
        "peak_mem_mb": peak_mem_mb,
        "cold_start_ms": cold_start_ms,
        "evidence": evidence,
        "mandatory_dependency": False,
    }


def focus_after_resize(focused, controls):
    """Focus restoration: keep focus if the control survives resize,
    else fall back to the first control (never to nothing)."""
    if not controls:
        return None
    return focused if focused in controls else controls[0]


def _self_check():
    deck = [{"id": "c1", "prompt": "2+2?", "answer": "4"}]
    g = StudyCards(deck)
    assert "answer" not in g.view()
    g.act("reveal")
    g.act("miss", callback_id="cb1")
    g.act("miss", callback_id="cb1")
    assert len(g.grades) == 1
    print("gui_presenter_compare self-check ok")


if __name__ == "__main__":
    _self_check()
