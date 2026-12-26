#!/usr/bin/env python3
"""Reveal-window guard for hidden-information commitments (#26103).

Commit/reveal helpers (earlier slices) only help if reveals happen
inside their window: after commitments close (never before, or later
committers can react), by the deadline, with a fresh nonce per round,
and visible only to the owner until reveal. Pure stdlib; caller
supplies events with integer ticks (no wall clock).
"""

from __future__ import annotations

_MIN_NONCE_LEN = 16


def check_reveals(events):
    """events: [{round, seat, owner, commit_tick, close_tick,
    reveal_tick, deadline_tick, nonce, viewers, public?}].
    Returns sorted findings."""
    findings = []
    seen_nonce = {}
    seen_reveal = set()
    for ev in events:
        rnd = ev.get("round")
        seat = ev.get("seat") or "<unnamed>"
        tag = f"{rnd}:{seat}"
        commit, close = ev.get("commit_tick"), ev.get("close_tick")
        reveal, deadline = ev.get("reveal_tick"), ev.get("deadline_tick")
        if commit is None:
            findings.append(f"missing-commit:{tag}")
        elif close is not None and commit > close:
            findings.append(f"commit-after-close:{tag}")
        if reveal is None:
            findings.append(f"missing-reveal:{tag}")
        else:
            if close is not None and reveal < close:
                findings.append(f"reveal-before-close:{tag}")
            if deadline is not None and reveal > deadline:
                findings.append(f"reveal-after-deadline:{tag}")
            if tag in seen_reveal:
                findings.append(f"duplicate-reveal:{tag}")
            seen_reveal.add(tag)
        nonce = ev.get("nonce") or ""
        if len(str(nonce)) < _MIN_NONCE_LEN:
            findings.append(f"nonce-too-short:{tag}")
        elif nonce in seen_nonce and seen_nonce[nonce] != tag:
            findings.append(f"nonce-reuse:{tag}:first={seen_nonce[nonce]}")
        else:
            seen_nonce[nonce] = tag
        owner = ev.get("owner") or seat
        if not ev.get("public"):
            for viewer in ev.get("viewers") or []:
                if viewer != owner:
                    findings.append(f"pre-reveal-leak:{tag}:{viewer}")
    return sorted(findings)


def _self_check():
    good = [
        {
            "round": 1,
            "seat": "a",
            "owner": "a",
            "commit_tick": 1,
            "close_tick": 5,
            "reveal_tick": 6,
            "deadline_tick": 10,
            "nonce": "n" * 32,
            "viewers": ["a"],
        }
    ]
    assert check_reveals(good) == []
    early = [dict(good[0], reveal_tick=4)]
    assert "reveal-before-close:1:a" in check_reveals(early)
    reused = good + [dict(good[0], round=2)]
    assert any(f.startswith("nonce-reuse:2:a") for f in check_reveals(reused))
    print("hidden_view_reveal_window_guard self-check ok")


if __name__ == "__main__":
    _self_check()
