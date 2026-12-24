#!/usr/bin/env python3
"""GitHub intake-triage planner (code#1480 slice).

Pure core of the intake rule: each orchestrator run polls the repos
for issues and issue comments since a persisted watermark, assesses
every new issue (priority, horizon, labels, triage comment), and
routes new comments -- the owner's are directives, others are state
signals.  Polling, label writes, and comment posting stay with the
umbrella; this module only decides what one pass should do, and it
never reprocesses an event at or below the watermark.
"""

from __future__ import annotations

import re
from dataclasses import dataclass

HIGH_WORDS = ("outage", "security", "data loss", "broken on main", "regression")
LOW_WORDS = ("typo", "docs", "polish", "nice to have", "cleanup")
DECISION_WORDS = ("decide", "decision", "should we", "which option", "approve")
FIXED_WORDS = ("fixed", "landed", "merged", "resolved")
BLOCKED_WORDS = ("blocked", "waiting on", "gated")


@dataclass(frozen=True)
class Event:
    kind: str  # "issue" or "comment"
    repo: str
    number: int
    event_id: int
    created_at: int  # epoch seconds
    author_is_owner: bool = False
    text: str = ""

    def __post_init__(self) -> None:
        if self.kind not in ("issue", "comment"):
            raise ValueError(f"unknown event kind {self.kind!r}")
        if not self.repo or self.number <= 0 or self.event_id <= 0:
            raise ValueError("event needs repo, number, and id")


def select_new(events: list[Event], watermarks: dict[str, int]) -> dict:
    """Events strictly past each repo watermark, deduped, in order.

    Returns the events to process and the advanced watermarks; the
    watermark only moves over events actually selected, so a failed
    pass can replay without skipping or double-processing.
    """
    seen: set[tuple[str, int]] = set()
    fresh: list[Event] = []
    for event in sorted(events, key=lambda e: (e.created_at, e.repo, e.event_id)):
        key = (event.repo, event.event_id)
        if key in seen:
            continue
        seen.add(key)
        if event.created_at > watermarks.get(event.repo, 0):
            fresh.append(event)
    advanced = dict(watermarks)
    for event in fresh:
        advanced[event.repo] = max(advanced.get(event.repo, 0), event.created_at)
    return {"events": fresh, "watermarks": advanced}


def assess_issue(event: Event) -> dict:
    """Priority/horizon/labels/route for one new issue."""
    if event.kind != "issue":
        raise ValueError("assess_issue needs an issue event")
    text = event.text.lower()
    if any(word in text for word in HIGH_WORDS):
        priority, horizon = "high", "now"
    elif any(word in text for word in LOW_WORDS):
        priority, horizon = "low", "later"
    else:
        priority, horizon = "normal", "next"
    needs_owner = any(word in text for word in DECISION_WORDS)
    route = "needs-owner" if needs_owner else "queued-for-sweep"
    labels = [f"priority/{priority}", horizon]
    comment = f"Triage: priority/{priority}, horizon {horizon}, route {route}."
    return {
        "number": event.number,
        "priority": priority,
        "horizon": horizon,
        "labels": labels,
        "route": route,
        "comment": comment,
    }


def route_comment(event: Event) -> dict:
    """Route one new comment on an open issue."""
    if event.kind != "comment":
        raise ValueError("route_comment needs a comment event")
    text = event.text.lower()
    if event.author_is_owner:
        match = re.search(r"priority[/ ](critical|high|normal|low)", text)
        return {
            "number": event.number,
            "route": "owning-lane",
            "directive": True,
            "priority_change": match.group(1) if match else None,
        }
    if any(word in text for word in FIXED_WORDS):
        state = "possibly-fixed"
    elif any(word in text for word in BLOCKED_WORDS):
        state = "possibly-blocked"
    else:
        state = "no-state-change"
    return {
        "number": event.number,
        "route": "reclassify" if state != "no-state-change" else "record",
        "directive": False,
        "state_signal": state,
    }


def plan_pass(events: list[Event], watermarks: dict[str, int]) -> dict:
    selected = select_new(events, watermarks)
    actions = [
        assess_issue(e) if e.kind == "issue" else route_comment(e)
        for e in selected["events"]
    ]
    return {"actions": actions, "watermarks": selected["watermarks"]}


def _self_check() -> None:
    events = [
        Event("issue", "code", 1, 10, 100, text="outage on main"),
        Event(
            "comment",
            "code",
            1,
            11,
            101,
            author_is_owner=True,
            text="make it priority/low",
        ),
        Event("issue", "code", 2, 12, 50, text="old, below watermark"),
    ]
    result = plan_pass(events, {"code": 90})
    assert [a["route"] for a in result["actions"]] == [
        "queued-for-sweep",
        "owning-lane",
    ], result
    assert result["watermarks"] == {"code": 101}
    print("github_intake_triage self-check ok")


if __name__ == "__main__":
    _self_check()
