#!/usr/bin/env python3
"""Guard core for #22064 (lane KU)."""

FIELDS = ("abi", "compiler_dialect", "app_identity", "state_codec")


def audit(profile, guest=None):
    guest = guest or {}
    f = []
    for k in FIELDS:
        if not profile.get(k):
            f.append(f"profile missing {k}")
        elif guest.get(k) != profile.get(k):
            f.append(f"{k} mismatch")
    if profile.get("floating"):
        f.append("profile must be pinned, not floating")
    if guest.get("replay") and not guest.get("replay_profile"):
        f.append("replay must name pinned profile")
    if guest.get("replay_profile") and guest.get("replay_profile") != profile.get(
        "name"
    ):
        f.append("replay profile mismatch")
    return f


def self_check():
    p = {
        "name": "counter-v1",
        "abi": "1",
        "compiler_dialect": "roc-1",
        "app_identity": "counter",
        "state_codec": "1",
    }
    assert audit(p, dict(p, replay=True, replay_profile="counter-v1")) == []
    assert audit(p, {})


if __name__ == "__main__":
    self_check()
    print("guest_profile_pin_guard self-check OK")
