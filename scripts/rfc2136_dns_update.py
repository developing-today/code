"""RFC 2136 DNS UPDATE conformance helper (issue #27466).

In-memory zone model pinning three rules: prerequisite evaluation is
atomic (any failed prerequisite rolls the whole update back), an
empty nonterminal counts as existing for YXDOMAIN/NXDOMAIN yet holds
no RRsets (the asymmetry), and the apex SOA/NS RRsets cannot be
deleted by an update.

Grounded in doc/20261217211903_research_supplement-rfc2136-dns-dynamic-update-prerequisites/README.md
(batch 21513-b316 Track E, cells E418-E420). Refs #21513, #18437, #20785.
Library module; no command line (operator-script contract #3352).
"""

from __future__ import annotations

import copy
from dataclasses import dataclass


def _norm(name: str) -> str:
    name = name.strip().lower()
    return name if name.endswith(".") else name + "."


@dataclass(frozen=True)
class Prereq:
    """kind: yxdomain|nxdomain|yxrrset|nxrrset; rdatas for value-dependent."""

    kind: str
    name: str
    rtype: str | None = None
    rdatas: frozenset[str] | None = None


@dataclass(frozen=True)
class Update:
    """kind: add|delete_rr|delete_rrset|delete_all."""

    kind: str
    name: str
    rtype: str | None = None
    rdata: str | None = None


class Zone:
    def __init__(self, apex: str) -> None:
        self.apex = _norm(apex)
        self.rrsets: dict[str, dict[str, set[str]]] = {
            self.apex: {
                "SOA": {"ns1 hostmaster 1 7200 3600 1209600 3600"},
                "NS": {"ns1."},
            }
        }

    def _exists(self, name: str) -> bool:
        """Node exists if it holds RRsets or is an empty nonterminal."""
        if name in self.rrsets:
            return True
        suffix = "." + name
        return any(owner.endswith(suffix) for owner in self.rrsets)

    def _prereq_ok(self, p: Prereq) -> bool:
        name = _norm(p.name)
        if p.kind == "yxdomain":
            return self._exists(name)
        if p.kind == "nxdomain":
            return not self._exists(name)
        if p.rtype is None:
            raise ValueError(f"{p.kind} requires rtype")
        have = self.rrsets.get(name, {}).get(p.rtype.upper())
        if p.kind == "yxrrset":
            if have is None:
                return False
            return p.rdatas is None or have == set(p.rdatas)
        if p.kind == "nxrrset":
            return have is None
        raise ValueError(f"unknown prerequisite {p.kind!r}")

    def apply(self, prereqs: list[Prereq], updates: list[Update]) -> str:
        """Return an RCODE name; on any failure the zone is unchanged."""
        for p in prereqs:
            if not self._prereq_ok(p):
                return {
                    "yxdomain": "NXDOMAIN",
                    "nxdomain": "YXDOMAIN",
                    "yxrrset": "NXRRSET",
                    "nxrrset": "YXRRSET",
                }[p.kind]
        staged = copy.deepcopy(self.rrsets)
        for u in updates:
            name = _norm(u.name)
            rtype = u.rtype.upper() if u.rtype else None
            protected = name == self.apex and (
                u.kind == "delete_all"
                or (rtype in ("SOA", "NS") and u.kind in ("delete_rrset", "delete_rr"))
            )
            if protected and u.kind != "add":
                # Refuse deleting apex SOA/NS (or the whole apex); for a
                # single-RR delete only refuse when it would empty the set.
                if (
                    u.kind != "delete_rr"
                    or len(staged.get(name, {}).get(rtype or "", ())) <= 1
                ):
                    return "REFUSED"
            if u.kind == "add":
                if rtype is None or u.rdata is None:
                    raise ValueError("add requires rtype and rdata")
                staged.setdefault(name, {}).setdefault(rtype, set()).add(u.rdata)
            elif u.kind == "delete_rr":
                if rtype in staged.get(name, {}):
                    staged[name][rtype].discard(u.rdata or "")
                    if not staged[name][rtype]:
                        del staged[name][rtype]
            elif u.kind == "delete_rrset":
                staged.get(name, {}).pop(rtype or "", None)
            elif u.kind == "delete_all":
                staged.pop(name, None)
            else:
                raise ValueError(f"unknown update {u.kind!r}")
            if name in staged and not staged[name]:
                del staged[name]
        self.rrsets = staged
        return "NOERROR"
