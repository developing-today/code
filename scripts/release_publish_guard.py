#!/usr/bin/env python3
"""Stale automatic-publish guard for release images (code#24498).

A delayed automatic publish must never move a mutable alias backwards,
claim another release's census, or be confused with an explicit rollback.
Pure policy core: callers supply publish records, this decides.
"""
from __future__ import annotations

import re
from dataclasses import dataclass

DIGEST_RE = re.compile(r"^sha256:[0-9a-f]{64}$")


@dataclass(frozen=True)
class Publish:
    release_id: str
    seq: int  # monotonic source order (commit index / build sequence)
    digest: str
    kind: str = "automatic"  # automatic | rollback | manual
    explicit: bool = False  # operator explicitly requested this publish


def validate(p: Publish) -> list[str]:
    errs = []
    if not p.release_id:
        errs.append("release_id required")
    if p.seq < 0:
        errs.append("seq must be >= 0")
    if not DIGEST_RE.match(p.digest):
        errs.append("digest must be sha256:<64 hex>")
    if p.kind not in ("automatic", "rollback", "manual"):
        errs.append(f"unknown kind {p.kind!r}")
    return errs


def immutable_tag(p: Publish) -> str:
    """Release-specific tag, independent of the mutable alias."""
    if validate(p):
        raise ValueError(validate(p))
    return f"rel-{p.release_id}-{p.digest[7:19]}"


def decide(current: Publish | None, candidate: Publish) -> tuple[str, str]:
    """Return (action, reason): publish | noop | refuse."""
    errs = validate(candidate)
    if errs:
        return "refuse", "; ".join(errs)
    if current is None:
        return "publish", "no current release"
    if candidate.kind == "rollback":
        if not candidate.explicit:
            return "refuse", "rollback requires explicit operator request"
        return "publish", "explicit rollback"
    if candidate.seq < current.seq:
        return "refuse", (
            f"stale automatic publish: seq {candidate.seq} < current "
            f"{current.seq} ({current.release_id}); alias must not go backwards"
        )
    if candidate.seq == current.seq:
        if candidate.digest == current.digest:
            return "noop", "same release and digest already live"
        return "refuse", "same seq, different digest: conflicting builds"
    return "publish", "newer release"


def census_belongs_to(publish: Publish, census_digest: str) -> bool:
    """A census only counts for the exact digest it measured."""
    return census_digest == publish.digest


def simulate(current: Publish | None, completions: list[Publish]) -> Publish | None:
    """Apply publishes in completion order; stale ones never win."""
    live = current
    for cand in completions:
        action, _ = decide(live, cand)
        if action == "publish":
            live = cand
    return live


def retention_plan(releases: list[Publish], live: Publish, keep: int = 5) -> list[str]:
    """Immutable tags safe to delete: beyond keep-newest, never the live one."""
    if keep < 1:
        raise ValueError("keep must be >= 1")
    ordered = sorted(releases, key=lambda p: p.seq, reverse=True)
    return [
        immutable_tag(p)
        for p in ordered[keep:]
        if p.digest != live.digest
    ]


def _self_check() -> None:
    d = lambda c: "sha256:" + c * 64
    a = Publish("a", 1, d("a"))
    b = Publish("b", 2, d("b"))
    assert simulate(None, [b, a]) is b
    assert simulate(None, [a, b]) is b
    assert decide(b, a)[0] == "refuse"
    print("release_publish_guard self-check ok")


if __name__ == "__main__":
    _self_check()
