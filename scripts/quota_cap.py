#!/usr/bin/env python3
"""QuotaCap 6-vector attenuable lease core (#22027, IDEA-0639).

Pure core for signed, Jini-leased, monotonically attenuable QuotaCap
tokens spanning CPU fuel, peak memory, storage bytes, journal
append rate, blob egress and query fan-out.  Delegation may only
shrink each vector component and shorten the lease; a child that
widens any dimension or outlives its parent is refused.  Dominant
Resource Fairness share is the max component fraction against hub
capacity.  Signing and hub scheduling stay with the umbrella.
"""

from dataclasses import dataclass

VECTORS = ("cpu_fuel", "peak_memory", "storage_bytes",
           "journal_append_rate", "blob_egress", "query_fanout")


class QuotaCapError(ValueError):
    """Malformed or widening QuotaCap delegation."""


@dataclass(frozen=True)
class QuotaCap:
    holder: str
    limits: tuple        # 6 non-negative ints, VECTORS order
    expires_at: int      # lease expiry, epoch seconds
    parent: str = ""     # holder of the delegating cap, "" at root


def _check_limits(limits):
    if len(limits) != len(VECTORS):
        raise QuotaCapError("limits must span exactly the 6 vectors")
    if any(not isinstance(v, int) or isinstance(v, bool) or v < 0
           for v in limits):
        raise QuotaCapError("limits must be non-negative integers")
    return tuple(limits)


def root_cap(holder, limits, expires_at):
    if not holder:
        raise QuotaCapError("cap needs a holder")
    return QuotaCap(holder, _check_limits(limits), int(expires_at))


def attenuate(parent, holder, limits, expires_at):
    """Delegate a strictly-contained child cap or refuse."""
    limits = _check_limits(limits)
    if not holder or holder == parent.holder:
        raise QuotaCapError("delegation needs a distinct holder")
    for name, child, cap in zip(VECTORS, limits, parent.limits):
        if child > cap:
            raise QuotaCapError(
                f"delegation widens {name}: {child} > parent {cap}")
    if expires_at > parent.expires_at:
        raise QuotaCapError("child lease outlives parent lease")
    return QuotaCap(holder, limits, int(expires_at), parent.holder)


def is_live(cap, now):
    return now < cap.expires_at


def check_usage(cap, usage, now):
    """Usage (6-vector) must fit the cap and the lease must be live."""
    usage = _check_limits(usage)
    if not is_live(cap, now):
        raise QuotaCapError(f"cap for {cap.holder!r} lease expired")
    for name, used, limit in zip(VECTORS, usage, cap.limits):
        if used > limit:
            raise QuotaCapError(f"{name} usage {used} exceeds cap {limit}")
    return True


def dominant_share(usage, capacity):
    """DRF dominant share: max usage/capacity fraction across vectors."""
    usage = _check_limits(usage)
    capacity = _check_limits(capacity)
    shares = []
    for name, used, cap in zip(VECTORS, usage, capacity):
        if cap == 0:
            if used:
                raise QuotaCapError(f"{name} used against zero capacity")
            shares.append(0.0)
        else:
            shares.append(used / cap)
    return max(shares)


def verify_chain(caps):
    """A delegation chain root..leaf must attenuate at every hop."""
    if not caps:
        raise QuotaCapError("empty delegation chain")
    if caps[0].parent:
        raise QuotaCapError("chain must start at a root cap")
    for parent, child in zip(caps, caps[1:]):
        if child.parent != parent.holder:
            raise QuotaCapError("chain link does not name its parent")
        attenuate(parent, child.holder, child.limits, child.expires_at)
    return caps[-1]


def _demo():
    root = root_cap("hub", (100, 100, 100, 10, 50, 20), 2000)
    child = attenuate(root, "world:a", (50, 100, 10, 10, 50, 5), 1500)
    assert verify_chain([root, child]).holder == "world:a"
    assert dominant_share((50, 0, 0, 0, 0, 0),
                          (100, 100, 100, 10, 50, 20)) == 0.5
    print("quota_cap ok")


if __name__ == "__main__":
    _demo()
