#!/usr/bin/env python3
"""Managed comment conflict/creation recovery guard (#9430).

Update by known comment ID + stable marker; Fleet-owned logical
role serialized (one writer per role); lost ack recovered by
marker search before re-create (no duplicate); verify-after-write
readback, conflict named not overwritten; never claim
exactly-once — at-least-once + dedupe is the honest contract.
"""


def evaluate(s):
    f = []
    if not s.get("stable_marker"):
        f.append("no-stable-marker")
    if not s.get("known_id_update"):
        f.append("update-without-known-id")
    if not s.get("role_serialized"):
        f.append("role-not-serialized")
    if s.get("recreate_without_marker_search"):
        f.append("recreate-without-marker-search")
    if not s.get("verify_readback"):
        f.append("no-verify-readback")
    if s.get("conflict_silently_overwritten"):
        f.append("conflict-silently-overwritten")
    if s.get("exactly_once_claimed"):
        f.append("exactly-once-claimed")
    if s.get("duplicate_managed_comments"):
        f.append("duplicate-managed-comments")
    return f


OK = {
    "stable_marker": True,
    "known_id_update": True,
    "role_serialized": True,
    "recreate_without_marker_search": False,
    "verify_readback": True,
    "conflict_silently_overwritten": False,
    "exactly_once_claimed": False,
    "duplicate_managed_comments": False,
}


def _self_check():
    assert evaluate(OK) == []
    assert "exactly-once-claimed" in evaluate(dict(OK, exactly_once_claimed=True))
    print("managed_comment_recovery_guard self-check OK")


if __name__ == "__main__":
    _self_check()
