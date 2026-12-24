#!/usr/bin/env python3
"""Hosted-world multi-node session-join policy core (#20629).

Pure core for the F12.11 session-join contract: authority stays
per-world with each world's own host (no single session coordinator
owns shared state; cross-world effects are messages between
authorities), hosted and p2p worlds are indistinguishable to the
session layer, a signed stream is required for admission (extra
attestation never substitutes for it), and a dropped node resumes
only with its resume token, replaying missed deltas rather than
re-deriving authority state.
"""
from __future__ import annotations

MAX_CATCHUP_DELTAS = 100_000
HOSTING_KINDS = ("hosted", "p2p")


class JoinError(ValueError):
    pass


def _name(value, field):
    if not isinstance(value, str) or not value.strip():
        raise JoinError(f"{field} must be a non-empty string")
    return value.strip()


def admit_join(world, session):
    """Decide admission of one world to a multi-node session.

    ``world``: {world_id, host_id, hosting, signed_stream,
    attestation}. ``session``: {session_id, members:[world_id]}.
    Returns the admission record; hosting kind is recorded for
    operations but never changes the verdict.
    """
    if not isinstance(world, dict) or not isinstance(session, dict):
        raise JoinError("world and session must be objects")
    world_id = _name(world.get("world_id"), "world_id")
    host_id = _name(world.get("host_id"), "host_id")
    _name(session.get("session_id"), "session_id")
    if world.get("hosting") not in HOSTING_KINDS:
        raise JoinError("hosting must be hosted or p2p")
    members = session.get("members")
    if not isinstance(members, list) or \
            not all(isinstance(m, str) for m in members):
        raise JoinError("members must be a list of world ids")
    if world_id in members:
        return {"admitted": False, "reason": "already_member",
                "world_id": world_id}
    if world.get("signed_stream") is not True:
        # Attestation is additive evidence only; it cannot replace
        # the signed stream that binds the world to its host.
        return {"admitted": False, "reason": "unsigned_stream",
                "world_id": world_id}
    return {
        "admitted": True,
        "world_id": world_id,
        "authority": host_id,
        "authority_model": "per_world",
        "cross_world_effects": "messages_between_authorities",
        "session_treatment": "hosting_indistinguishable",
    }


def plan_resume(drop, resume):
    """What a dropped node owes on resume.

    ``drop``: {world_id, last_seen_seq, resume_token}.
    ``resume``: {world_id, resume_token, head_seq}.
    Missed deltas are replayed in order; beyond the catch-up bound
    the node must take a fresh snapshot instead of an unbounded
    replay. Authority state is never re-derived from peers.
    """
    if not isinstance(drop, dict) or not isinstance(resume, dict):
        raise JoinError("drop and resume must be objects")
    if _name(drop.get("world_id"), "world_id") != \
            _name(resume.get("world_id"), "world_id"):
        return {"resumed": False, "reason": "world_mismatch"}
    token = drop.get("resume_token")
    if not isinstance(token, str) or not token or \
            resume.get("resume_token") != token:
        return {"resumed": False, "reason": "bad_resume_token"}
    last = drop.get("last_seen_seq")
    head = resume.get("head_seq")
    for value, field in ((last, "last_seen_seq"), (head, "head_seq")):
        if not isinstance(value, int) or isinstance(value, bool) \
                or value < 0:
            raise JoinError(f"{field} must be a non-negative integer")
    if head < last:
        return {"resumed": False, "reason": "head_behind_last_seen"}
    missed = head - last
    if missed > MAX_CATCHUP_DELTAS:
        return {"resumed": True, "mode": "snapshot",
                "missed_deltas": missed,
                "rederive_authority": False}
    return {"resumed": True, "mode": "replay",
            "from_seq": last + 1, "to_seq": head,
            "missed_deltas": missed, "rederive_authority": False}


def _self_check():
    world = {"world_id": "w1", "host_id": "h1", "hosting": "hosted",
             "signed_stream": True}
    session = {"session_id": "s1", "members": []}
    assert admit_join(world, session)["admitted"]
    assert admit_join({**world, "hosting": "p2p"},
                      session)["admitted"]
    assert not admit_join({**world, "signed_stream": False,
                           "attestation": "tpm"},
                          session)["admitted"]
    plan = plan_resume({"world_id": "w1", "last_seen_seq": 5,
                        "resume_token": "t"},
                       {"world_id": "w1", "resume_token": "t",
                        "head_seq": 9})
    assert plan["mode"] == "replay" and plan["missed_deltas"] == 4
    print("hosted_session_join_policy self-check ok")


if __name__ == "__main__":
    _self_check()
