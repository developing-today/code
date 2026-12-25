#!/usr/bin/env python3
"""IdCapChain v2 / id-willow/v1 profile core (#21527 slice).

Meadowcap-style 3D capability Areas (namespace, path prefix, time
range) with containment and intersection; delegation chains that may
only attenuate (each hop's area must be contained in its parent's);
and the two revocation conventions: append-only (revocation records
accumulate, nothing is pruned) vs prefix-prunable (a revoked prefix
drops every grant under it). Communal areas are delegable by any
holder; owned areas only by their owner.
"""

from __future__ import annotations

from dataclasses import dataclass


class CapError(ValueError):
    pass


@dataclass(frozen=True)
class Area:
    namespace: str
    path_prefix: tuple  # tuple[str, ...]
    time_start: int  # inclusive, microseconds
    time_end: int  # exclusive; must exceed start
    communal: bool = True
    owner: str | None = None

    def __post_init__(self):
        if not self.namespace:
            raise CapError("area namespace required")
        if self.time_end <= self.time_start:
            raise CapError("area time range empty or inverted")
        if any(not seg or "/" in seg for seg in self.path_prefix):
            raise CapError("path segments must be non-empty and slash-free")
        if not self.communal and not self.owner:
            raise CapError("owned area requires an owner")

    def contains(self, other: "Area") -> bool:
        return (
            self.namespace == other.namespace
            and other.path_prefix[: len(self.path_prefix)] == self.path_prefix
            and self.time_start <= other.time_start
            and other.time_end <= self.time_end
        )

    def intersect(self, other: "Area") -> "Area | None":
        if self.namespace != other.namespace:
            return None
        if self.contains(other):
            deeper, shallower = other, self
        elif other.contains(self):
            deeper, shallower = self, other
        else:
            # Path prefixes must still nest for any overlap.
            a, b = self.path_prefix, other.path_prefix
            if a[: len(b)] != b and b[: len(a)] != a:
                return None
            deeper = self if len(a) >= len(b) else other
            shallower = other if deeper is self else self
        start = max(self.time_start, other.time_start)
        end = min(self.time_end, other.time_end)
        if end <= start:
            return None
        communal = self.communal and other.communal
        owner = None if communal else (self.owner or other.owner)
        if not communal and self.owner and other.owner and self.owner != other.owner:
            return None  # owned by different owners: no joint area
        return Area(self.namespace, deeper.path_prefix, start, end, communal, owner)


@dataclass(frozen=True)
class Grant:
    grantor: str
    grantee: str
    area: Area


class CapChain:
    """A delegation chain rooted in a root grant. Every hop must
    attenuate: the delegated area is contained in the delegator's
    area, and owned areas delegate only from their owner."""

    def __init__(self, root: Grant):
        self.grants: list[Grant] = [root]

    @property
    def tip(self) -> Grant:
        return self.grants[-1]

    def delegate(self, grantor: str, grantee: str, area: Area) -> Grant:
        tip = self.tip
        if grantor != tip.grantee:
            raise CapError("only the current holder may delegate")
        if not tip.area.contains(area):
            raise CapError("delegation must attenuate within the held area")
        if not tip.area.communal and grantor != tip.area.owner:
            raise CapError("owned area delegates only from its owner")
        if area.communal and not tip.area.communal:
            raise CapError("owned area cannot widen to communal")
        grant = Grant(grantor, grantee, area)
        self.grants.append(grant)
        return grant

    def verify(self) -> bool:
        for parent, child in zip(self.grants, self.grants[1:]):
            if child.grantor != parent.grantee:
                return False
            if not parent.area.contains(child.area):
                return False
        return True


class RevocationLog:
    """Two conventions over the same grant set.

    append-only: revocations are records; a grant is live iff no
    revocation names it. Nothing is ever pruned, so history audits.
    prefix-prunable: revoking a path prefix drops every grant whose
    area sits under it (Willow-style pruning); the pruned set is
    reported so callers can garbage-collect.
    """

    def __init__(self):
        self._revoked_ids: set[str] = set()
        self._revoked_prefixes: list[tuple[str, tuple]] = []

    def revoke_id(self, grant_id: str) -> None:
        self._revoked_ids.add(grant_id)

    def revoke_prefix(self, namespace: str, path_prefix: tuple) -> None:
        self._revoked_prefixes.append((namespace, tuple(path_prefix)))

    def is_live(self, grant_id: str, area: Area) -> bool:
        if grant_id in self._revoked_ids:
            return False
        for ns, prefix in self._revoked_prefixes:
            if ns == area.namespace and area.path_prefix[: len(prefix)] == prefix:
                return False
        return True

    def prunable(self, grants: dict) -> list[str]:
        """Grant ids a prefix-pruning pass may drop."""
        return sorted(
            gid
            for gid, area in grants.items()
            if any(
                ns == area.namespace and area.path_prefix[: len(p)] == p
                for ns, p in self._revoked_prefixes
            )
        )


def self_check() -> None:
    root_area = Area("ns1", ("docs",), 0, 1000)
    chain = CapChain(Grant("root", "alice", root_area))
    chain.delegate("alice", "bob", Area("ns1", ("docs", "a"), 100, 500))
    try:
        chain.delegate("bob", "carol", Area("ns1", ("docs",), 0, 1000))
        raise AssertionError("widening delegation accepted")
    except CapError:
        pass
    assert chain.verify()
    inter = root_area.intersect(Area("ns1", ("docs", "b"), 500, 2000))
    assert inter is not None and inter.time_end == 1000
    log = RevocationLog()
    log.revoke_prefix("ns1", ("docs", "a"))
    assert not log.is_live("g1", Area("ns1", ("docs", "a", "x"), 0, 10))
    assert log.is_live("g2", Area("ns1", ("docs", "b"), 0, 10))
    print("idcap_chain self-check ok")


if __name__ == "__main__":
    self_check()
