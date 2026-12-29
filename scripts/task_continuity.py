#!/usr/bin/env python3
"""Semantic task continuity across fold/resize/split/surface change (#22593).

Pure core: one semantic task (selected entity, focus, draft, scroll anchor,
explicit pending operation) survives narrow -> wide -> hinge -> narrow and a
second-process restore, with per-window ephemeral state, access rechecked on
restore, exactly-once pending-operation application, hinge-avoiding layout,
and a one-pane fallback when posture is unavailable.

Host wiring (browser emulation, physical folding device) stays on the
umbrella; this module is the host-independent decision core.
"""

from __future__ import annotations

import json
from dataclasses import dataclass, field

SNAPSHOT_VERSION = 1
DUAL_PANE_MIN_EFFECTIVE_WIDTH = 720  # CSS px after zoom


@dataclass
class TaskState:
    selected_entity: str | None
    focus_id: str | None
    draft: str = ""
    draft_cursor: int = 0
    scroll_anchor: str | None = None
    pending_op: dict | None = None  # {"key": idempotency key, "kind": str, ...}

    def snapshot(self) -> str:
        return json.dumps(
            {
                "version": SNAPSHOT_VERSION,
                "selected_entity": self.selected_entity,
                "focus_id": self.focus_id,
                "draft": self.draft,
                "draft_cursor": self.draft_cursor,
                "scroll_anchor": self.scroll_anchor,
                "pending_op": self.pending_op,
            },
            sort_keys=True,
        )


def restore(snapshot: str, access_ok: bool) -> dict:
    """Restore in a second process; access is rechecked before any content.

    On denied access the draft and selection are withheld (named refusal),
    never partially leaked.
    """
    data = json.loads(snapshot)
    if data.get("version") != SNAPSHOT_VERSION:
        return {"result": "refused", "reason": "unknown snapshot version"}
    if not access_ok:
        return {"result": "refused", "reason": "access recheck failed on restore"}
    state = TaskState(
        selected_entity=data["selected_entity"],
        focus_id=data["focus_id"],
        draft=data["draft"],
        draft_cursor=data["draft_cursor"],
        scroll_anchor=data["scroll_anchor"],
        pending_op=data["pending_op"],
    )
    return {"result": "restored", "state": state}


@dataclass
class PendingOpLedger:
    """Exactly-once application: replaying a restore never duplicates an edit."""

    applied_keys: set[str] = field(default_factory=set)

    def apply(self, state: TaskState) -> str:
        if state.pending_op is None:
            return "none"
        key = state.pending_op["key"]
        if key in self.applied_keys:
            return "duplicate-suppressed"
        self.applied_keys.add(key)
        state.pending_op = None
        return "applied"


def layout_decision(
    width_px: int,
    posture: str | None,
    zoom_percent: int = 100,
    rtl: bool = False,
    hinge: tuple[int, int] | None = None,
) -> dict:
    """Pane layout for a surface; posture unavailable falls back to one pane.

    `hinge` is (start, end) in px from the leading edge. In dual-pane the
    pane boundary is placed at the hinge so no content sits under it.
    200% zoom halves effective width and can collapse dual-pane to one.
    """
    if width_px <= 0 or zoom_percent <= 0:
        raise ValueError("width and zoom must be positive")
    effective = width_px * 100 // zoom_percent
    if posture is None:
        return {
            "panes": 1,
            "reason": "posture unavailable; one-pane fallback",
            "boundary_px": None,
            "mirrored": rtl,
        }
    if effective < DUAL_PANE_MIN_EFFECTIVE_WIDTH:
        return {
            "panes": 1,
            "reason": "below dual-pane width threshold",
            "boundary_px": None,
            "mirrored": rtl,
        }
    boundary = effective // 2
    if hinge is not None:
        start, end = hinge
        if not (0 <= start < end <= effective):
            raise ValueError("hinge outside surface")
        # Boundary at hinge centre: neither pane's content crosses the hinge.
        boundary = (start + end) // 2
    return {"panes": 2, "reason": "dual-pane", "boundary_px": boundary, "mirrored": rtl}


@dataclass
class WindowSet:
    """Ephemeral view state is per window; windows never share drafts."""

    windows: dict[str, TaskState] = field(default_factory=dict)

    def open(self, window_id: str, state: TaskState) -> None:
        # Copy on open so later edits in one window cannot alias another.
        self.windows[window_id] = TaskState(
            selected_entity=state.selected_entity,
            focus_id=state.focus_id,
            draft=state.draft,
            draft_cursor=state.draft_cursor,
            scroll_anchor=state.scroll_anchor,
            pending_op=dict(state.pending_op) if state.pending_op else None,
        )


def replay_postures(state: TaskState, surfaces: list[dict]) -> list[dict]:
    """Replay narrow -> wide -> hinge -> narrow; state identity is retained."""
    trace = []
    for surface in surfaces:
        decision = layout_decision(**surface)
        trace.append(
            {
                **decision,
                "selected_entity": state.selected_entity,
                "focus_id": state.focus_id,
                "draft_cursor": state.draft_cursor,
                "scroll_anchor": state.scroll_anchor,
            }
        )
    return trace


def _self_check() -> None:
    state = TaskState(
        selected_entity="checklist:1",
        focus_id="draft-input",
        draft="milk",
        draft_cursor=4,
        scroll_anchor="item:3",
        pending_op={"key": "op-1", "kind": "save-edit"},
    )
    trace = replay_postures(
        state,
        [
            {"width_px": 400, "posture": "flat"},
            {"width_px": 1200, "posture": "flat"},
            {"width_px": 1200, "posture": "half-opened", "hinge": (580, 620)},
            {"width_px": 400, "posture": "flat"},
        ],
    )
    assert [t["panes"] for t in trace] == [1, 2, 2, 1]
    assert trace[2]["boundary_px"] == 600
    assert all(t["selected_entity"] == "checklist:1" for t in trace)
    restored = restore(state.snapshot(), access_ok=True)
    assert restored["result"] == "restored"
    ledger = PendingOpLedger()
    assert ledger.apply(restored["state"]) == "applied"
    again = restore(state.snapshot(), access_ok=True)["state"]
    assert ledger.apply(again) == "duplicate-suppressed"
    assert restore(state.snapshot(), access_ok=False)["result"] == "refused"
    print("task_continuity self-check ok")


if __name__ == "__main__":
    _self_check()
