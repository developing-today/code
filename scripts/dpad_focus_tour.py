#!/usr/bin/env python3
"""Deterministic D-pad focus tour for a shared TV + private companion (#22594).

Pure core: directional focus movement over placed controls, a reachability
tour proving every control is reachable with four directions only, a stable
back stack, and the shared-screen projection rules (read-only unless an
action is explicitly authorized; private fields never projected).

Host wiring (TV remote, simulator, companion transport) stays on the
umbrella; this module is the host-independent decision core.
"""

from __future__ import annotations

from collections import deque
from dataclasses import dataclass, field

DIRECTIONS = ("up", "down", "left", "right")

# Fields that must never appear on the shared screen, whatever the payload.
PRIVATE_FIELDS = frozenset(
    {"voter_identity", "account_list", "private_search_history", "session_token"}
)


@dataclass(frozen=True)
class Control:
    id: str
    x: int
    y: int
    w: int
    h: int
    label: str
    text_fallback: str
    action: str | None = None  # None = informational, not activatable

    @property
    def cx(self) -> int:
        return self.x + self.w // 2

    @property
    def cy(self) -> int:
        return self.y + self.h // 2


def validate_controls(controls: list[Control]) -> list[str]:
    """Every control needs a visible label and a text fallback."""
    problems = []
    seen: set[str] = set()
    for c in controls:
        if c.id in seen:
            problems.append(f"duplicate control id: {c.id}")
        seen.add(c.id)
        if not c.label.strip():
            problems.append(f"{c.id}: missing visible label")
        if not c.text_fallback.strip():
            problems.append(f"{c.id}: missing text fallback")
        if c.w <= 0 or c.h <= 0:
            problems.append(f"{c.id}: non-positive size")
    return problems


def move(controls: list[Control], current_id: str, direction: str) -> str:
    """Nearest control strictly in `direction`; deterministic tie-break by id.

    Score = primary-axis distance + 2 * cross-axis misalignment, so a
    slightly farther but aligned control beats a nearer diagonal one.
    Returns current_id when nothing lies that way (focus stays, never wraps
    silently to an unrelated control).
    """
    if direction not in DIRECTIONS:
        raise ValueError(f"unknown direction: {direction}")
    by_id = {c.id: c for c in controls}
    cur = by_id[current_id]
    best: tuple[int, str] | None = None
    for c in controls:
        if c.id == current_id:
            continue
        dx, dy = c.cx - cur.cx, c.cy - cur.cy
        if direction == "right" and dx > 0:
            score = dx + 2 * abs(dy)
        elif direction == "left" and dx < 0:
            score = -dx + 2 * abs(dy)
        elif direction == "down" and dy > 0:
            score = dy + 2 * abs(dx)
        elif direction == "up" and dy < 0:
            score = -dy + 2 * abs(dx)
        else:
            continue
        cand = (score, c.id)
        if best is None or cand < best:
            best = cand
    return best[1] if best else current_id


def focus_tour(controls: list[Control], start_id: str) -> dict:
    """BFS over directional moves only; report reachability + a witness path."""
    ids = {c.id for c in controls}
    if start_id not in ids:
        raise ValueError(f"unknown start control: {start_id}")
    paths: dict[str, list[str]] = {start_id: []}
    queue = deque([start_id])
    while queue:
        node = queue.popleft()
        for d in DIRECTIONS:
            nxt = move(controls, node, d)
            if nxt != node and nxt not in paths:
                paths[nxt] = paths[node] + [d]
                queue.append(nxt)
    unreachable = sorted(ids - paths.keys())
    return {
        "reachable": sorted(paths.keys()),
        "unreachable": unreachable,
        "paths": paths,
        "complete": not unreachable,
    }


@dataclass
class PresenterSession:
    """Shared-screen session: read-only by default, stable back behavior."""

    controls: list[Control]
    focus_id: str
    authorized_actions: frozenset[str] = frozenset()
    back_stack: list[str] = field(default_factory=list)

    def navigate(self, direction: str) -> str:
        nxt = move(self.controls, self.focus_id, direction)
        if nxt != self.focus_id:
            self.back_stack.append(self.focus_id)
            self.focus_id = nxt
        return self.focus_id

    def back(self) -> str:
        """Stable back: pops one step; at the root it is a named no-op."""
        if self.back_stack:
            self.focus_id = self.back_stack.pop()
            return "back"
        return "at-root"

    def select(self) -> dict:
        """Activating on the shared screen needs explicit authorization."""
        control = next(c for c in self.controls if c.id == self.focus_id)
        if control.action is None:
            return {"result": "informational", "control": control.id}
        if control.action not in self.authorized_actions:
            return {
                "result": "refused",
                "control": control.id,
                "reason": "shared screen is read-only; action not authorized",
            }
        return {"result": "activated", "control": control.id, "action": control.action}


def _project_value(value, depth=0):
    """Copy JSON-like public values, rejecting unknown types and deep cycles."""
    if depth >= 32:
        return None
    if isinstance(value, dict):
        return {
            k: _project_value(v, depth + 1)
            for k, v in value.items()
            if isinstance(k, str) and k.casefold() not in PRIVATE_FIELDS
        }
    if isinstance(value, list):
        return [_project_value(v, depth + 1) for v in value]
    if value is None or type(value) in (str, bool, int, float):
        return value
    return None


def project_payload(payload: dict, allowed_fields: frozenset[str]) -> dict:
    """Allowlist projection for the shared screen.

    The caller must select public fields. Reserved private keys are dropped at
    every nested level, even if a top-level container is allowed. The result
    is detached from the source; it cannot mirror later private mutations.
    """
    return {
        k: _project_value(v)
        for k, v in payload.items()
        if isinstance(k, str)
        and k in allowed_fields
        and k.casefold() not in PRIVATE_FIELDS
    }


def _self_check() -> None:
    controls = [
        Control("title", 0, 0, 400, 60, "Departure", "Departure card"),
        Control("approve", 0, 100, 180, 60, "Approve", "Approve projection", "approve"),
        Control("dismiss", 220, 100, 180, 60, "Dismiss", "Dismiss card", "dismiss"),
    ]
    assert validate_controls(controls) == []
    tour = focus_tour(controls, "title")
    assert tour["complete"], tour
    session = PresenterSession(controls, "title")
    session.navigate("down")
    assert session.select()["result"] == "refused"
    assert session.back() == "back" and session.focus_id == "title"
    projected = project_payload(
        {"title": "Train", "voter_identity": "x"},
        frozenset({"title", "voter_identity"}),
    )
    assert projected == {"title": "Train"}
    print("dpad_focus_tour self-check ok")


if __name__ == "__main__":
    _self_check()
