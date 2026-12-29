#!/usr/bin/env python3
"""World graduation/evacuation guard (#22012).

Migrate graduates Shape 1->3->4 and evacuate exits a hostile hub
4->3->1 from mirror/export, over one signed journal plus BLAKE3
blob-closure bundle with a signed WorldMoved petname handoff.
Hosted-worker POST /v1/import restore parity is part of the same
contract. Closure is verified complete before any switch; the old
hub is never trusted during evacuation. Pure core; live verbs and
routes stay with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass

GRADUATE = ((1, 3), (3, 4))
EVACUATE = ((4, 3), (3, 1))


@dataclass(frozen=True)
class Move:
    name: str
    graduate_steps: tuple = GRADUATE
    evacuate_steps: tuple = EVACUATE
    signed_journal: bool = True
    blake3_closure: bool = True
    closure_verified: bool = True
    signed_petname_handoff: bool = True
    import_route_parity: bool = True
    evacuate_from_mirror: bool = True
    trusts_old_hub: bool = False
    switch_before_verify: bool = False


def validate(items) -> list:
    f = []
    for it in items:
        p = f"{it.name}:"
        if tuple(it.graduate_steps) != GRADUATE:
            f.append(f"{p} graduation path is not Shape 1->3->4")
        if tuple(it.evacuate_steps) != EVACUATE:
            f.append(f"{p} evacuation path is not Shape 4->3->1")
        if not it.signed_journal:
            f.append(f"{p} journal not signed")
        if not it.blake3_closure:
            f.append(f"{p} blob closure not BLAKE3 bundle")
        if not it.closure_verified:
            f.append(f"{p} blob closure not verified complete")
        if not it.signed_petname_handoff:
            f.append(f"{p} WorldMoved petname handoff not signed")
        if not it.import_route_parity:
            f.append(f"{p} hosted-worker POST /v1/import parity missing")
        if not it.evacuate_from_mirror:
            f.append(f"{p} evacuation not from mirror/export")
        if it.trusts_old_hub:
            f.append(f"{p} hostile hub trusted during evacuation")
        if it.switch_before_verify:
            f.append(f"{p} switch happens before closure verification")
    return f


def _self_check():
    assert validate([Move("a")]) == []
    assert validate([Move("a", trusts_old_hub=True)])
    assert validate([Move("a", graduate_steps=((1, 4),))])
    assert validate([Move("a", import_route_parity=False)])
    print("world_graduation_evacuation_guard self-check OK")


if __name__ == "__main__":
    _self_check()
