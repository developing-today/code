#!/usr/bin/env python3
"""RFC 8020 NXDOMAIN synthesis / ENT / CNAME scoping (#27320).

Zone model: a mapping of owner name -> record types present,
under one apex.  Three answers must not be conflated:

* A name with records but not the queried type, and an Empty
  Non-Terminal (no records, but a descendant exists), both get
  NOERROR/NODATA -- never NXDOMAIN.
* A name that does not exist gets NXDOMAIN, and per RFC 8020
  ("NXDOMAIN: There Really Is Nothing Underneath") every name
  underneath it is also NXDOMAIN, so a resolver may synthesize
  NXDOMAIN for descendants of a cached NXDOMAIN name without
  querying -- but not for siblings or ancestors.
* A CNAME whose target does not exist yields NXDOMAIN for the
  *target*; the CNAME owner itself exists, so the NXDOMAIN
  scope (and any synthesis from it) is the target subtree,
  not the owner's.
"""


def _norm(name):
    return str(name).strip().lower().rstrip(".") + "."


class Zone:
    def __init__(self, apex, records):
        self.apex = _norm(apex)
        self.records = {}
        for name, types in (records or {}).items():
            self.records[_norm(name)] = {str(t).upper() for t in types}
        self.records.setdefault(self.apex, {"SOA", "NS"})
        # Empty Non-Terminals: ancestors of existing names, in-zone.
        self.ents = set()
        for name in list(self.records):
            labels = name.rstrip(".").split(".")
            for i in range(1, len(labels)):
                ancestor = ".".join(labels[i:]) + "."
                if ancestor == self.apex or ancestor.endswith("." + self.apex):
                    if ancestor not in self.records:
                        self.ents.add(ancestor)

    def _in_zone(self, name):
        return name == self.apex or name.endswith("." + self.apex)

    def classify(self, name):
        """'exists', 'ent', or 'nxdomain' for an in-zone name."""
        name = _norm(name)
        if not self._in_zone(name):
            raise ValueError(f"{name} is outside zone {self.apex}")
        if name in self.records:
            return "exists"
        if name in self.ents:
            return "ent"
        return "nxdomain"

    def answer(self, qname, qtype, cname_targets=None):
        """Return dict(rcode, nodata, nxdomain_name, cname_chain)."""
        qname = _norm(qname)
        qtype = str(qtype).upper()
        kind = self.classify(qname)
        if kind == "nxdomain":
            return {
                "rcode": "NXDOMAIN",
                "nodata": False,
                "nxdomain_name": qname,
                "cname_chain": [],
            }
        if kind == "ent":
            return {
                "rcode": "NOERROR",
                "nodata": True,
                "nxdomain_name": None,
                "cname_chain": [],
            }
        types = self.records[qname]
        if "CNAME" in types and qtype != "CNAME":
            target = _norm((cname_targets or {})[qname])
            followed = self.answer(target, qtype, cname_targets)
            followed["cname_chain"] = [qname] + followed["cname_chain"]
            return followed
        return {
            "rcode": "NOERROR",
            "nodata": qtype not in types,
            "nxdomain_name": None,
            "cname_chain": [],
        }


def can_synthesize_nxdomain(cached_nxdomain, qname):
    """RFC 8020: descendants of an NXDOMAIN name are NXDOMAIN."""
    cached = _norm(cached_nxdomain)
    qname = _norm(qname)
    return qname != cached and qname.endswith("." + cached)
