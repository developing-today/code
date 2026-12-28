#!/usr/bin/env python3
"""friend_ticket_hosting_guard (#22017). Ticket friend hosting: id://ticket invite, QR join, dumb-relay fallback, pre-flight capability diff, honest offline-host UX, queued turns, friend-hub handover optional. Pure decision core; live wiring stays with umbrella."""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class FriendTicketHostingGuardSlice:
    name: str
    ticket_invite: bool = False
    qr_join: bool = False
    relay_fallback: bool = False
    preflight_diff: bool = False
    offline_ux_honest: bool = False
    turns_queued: bool = False
    handover_optional: bool = False
    ticket_expiry: bool = False


def validate(items) -> list:
    f = []
    seen = set()
    for t in items:
        if t.name in seen:
            f.append(f"{t.name}: duplicate slice name")
        seen.add(t.name)
        if not t.name.strip():
            f.append("slice name required")
        if not t.ticket_invite:
            f.append(f"{t.name}: id://ticket invite required")
        if not t.qr_join:
            f.append(f"{t.name}: QR join path required")
        if not t.relay_fallback:
            f.append(f"{t.name}: dumb-relay fallback required")
        if not t.preflight_diff:
            f.append(f"{t.name}: pre-flight capability/performance diff required")
        if not t.offline_ux_honest:
            f.append(f"{t.name}: offline-host status must be honest")
        if not t.turns_queued:
            f.append(f"{t.name}: locally queued turns while host asleep")
        if not t.handover_optional:
            f.append(f"{t.name}: friend-hub handover must be optional")
        if not t.ticket_expiry:
            f.append(f"{t.name}: ticket validity window required")
    return f


def _sound():
    return FriendTicketHostingGuardSlice(
        "s1", True, True, True, True, True, True, True, True
    )


def _self_check():
    assert validate([_sound()]) == []
    assert validate([FriendTicketHostingGuardSlice("s2")])
    print("friend_ticket_hosting_guard self-check OK")


if __name__ == "__main__":
    _self_check()
