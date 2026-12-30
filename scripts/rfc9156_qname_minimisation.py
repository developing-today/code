#!/usr/bin/env python3
"""RFC 9156 DNS QNAME minimisation query planner.

A minimising resolver does not hand the full QNAME to every authority on
the path.  Starting from the longest known zone cut, it reveals one
additional label at a time, using a benign QTYPE (A, or AAAA when the
final query is AAAA) for the intermediate queries, until it reaches the
name it actually wants and asks the real QTYPE.

Rules enforced here:

* Intermediate (minimised) queries never carry zone-cut or meta QTYPEs
  (DS, NSEC, ANY, AXFR, ...): those types only make sense at an exact
  name, so a final query for one of them is sent un-minimised rather
  than leaking it label-by-label.
* Deep names cannot turn into a query storm: at most
  ``MAX_MINIMISATION_ITERATIONS`` intermediate queries are planned.
  Labels beyond the cap are collapsed into the first query, so the
  first revealed name may carry several labels at once (the privacy
  loss is bounded and explicit, the iteration count is not).
* Known zone cuts are the starting point: labels at or above the
  longest known cut are not re-asked.
* Response handling distinguishes strict mode (NXDOMAIN to a minimised
  query ends resolution) from relaxed mode (RFC 9156 section 2.3: an
  NXDOMAIN or empty answer to a minimised query is not authoritative
  for the full name, so resolution continues with the next label).
"""

from __future__ import annotations

from dataclasses import dataclass

__all__ = [
    "MinimisationError",
    "Query",
    "MAX_MINIMISATION_ITERATIONS",
    "META_QTYPES",
    "plan_queries",
    "next_after_response",
]

# Explicit cap asserted by the tests: a name with more labels than this
# above the known zone cut collapses its leftmost labels into query one.
MAX_MINIMISATION_ITERATIONS = 10

# QTYPEs that must never appear on a minimised (intermediate) query:
# zone-cut types and meta types (RFC 9156 section 2.2 discussion).
META_QTYPES = frozenset(
    {"DS", "NSEC", "NSEC3", "ANY", "AXFR", "IXFR", "OPT", "NULL", "KEY", "SIG"}
)

_KNOWN_QTYPES = META_QTYPES | frozenset(
    {
        "A",
        "AAAA",
        "NS",
        "CNAME",
        "SOA",
        "PTR",
        "MX",
        "TXT",
        "SRV",
        "CAA",
        "HTTPS",
        "SVCB",
        "TLSA",
        "SSHFP",
        "DNSKEY",
        "RRSIG",
        "NAPTR",
        "CERT",
        "DNAME",
        "OPENPGPKEY",
        "CSYNC",
        "ZONEMD",
        "SMIMEA",
        "URI",
        "RP",
        "HINFO",
        "LOC",
        "KX",
        "SRV",
        "AFSDB",
    }
)


class MinimisationError(ValueError):
    """Raised for an unplannable name or QTYPE."""


@dataclass(frozen=True)
class Query:
    name: str  # fully qualified, trailing dot
    qtype: str
    final: bool  # True only for the query carrying the real QTYPE/name


def _labels(name: str) -> list[str]:
    if not isinstance(name, str) or not name.strip():
        raise MinimisationError("name must be a non-empty string")
    stripped = name.strip().rstrip(".")
    if not stripped:
        return []  # the root
    labels = stripped.split(".")
    for label in labels:
        if not label or len(label) > 63:
            raise MinimisationError(f"invalid label {label!r} in {name!r}")
        if any(ord(c) < 0x21 or ord(c) == 0x7F for c in label):
            raise MinimisationError(f"control/space character in label {label!r}")
    if sum(len(label) + 1 for label in labels) + 1 > 255:
        raise MinimisationError(f"name exceeds 255 octets: {name!r}")
    return labels


def _fqdn(labels: list[str]) -> str:
    return ".".join(labels) + "." if labels else "."


def plan_queries(
    qname: str,
    qtype: str,
    known_zone_cuts: tuple[str, ...] = (),
    max_iterations: int = MAX_MINIMISATION_ITERATIONS,
) -> list[Query]:
    """Plan the minimised query sequence for ``qname``/``qtype``.

    The last query is always the exact name with the real QTYPE; every
    earlier query reveals exactly one more label than its predecessor
    (except a cap-collapsed first query) and uses A/AAAA.
    """
    qtype = qtype.upper()
    if qtype not in _KNOWN_QTYPES:
        raise MinimisationError(f"unknown QTYPE {qtype!r}")
    if max_iterations < 1:
        raise MinimisationError("max_iterations must be at least 1")
    labels = _labels(qname)
    if not labels:
        return [Query(".", qtype, final=True)]

    # Longest known zone cut that is a proper suffix of the name.
    cut_len = 0
    for cut in known_zone_cuts:
        cut_labels = _labels(cut)
        if (
            len(cut_labels) < len(labels)
            and labels[len(labels) - len(cut_labels) :] == cut_labels
            and len(cut_labels) > cut_len
        ):
            cut_len = len(cut_labels)

    # Meta/zone-cut QTYPEs are asked once, at the exact name: minimising
    # them would either leak the type per-label or ask it at names where
    # it is meaningless.
    if qtype in META_QTYPES:
        return [Query(_fqdn(labels), qtype, final=True)]

    intermediate_qtype = "AAAA" if qtype == "AAAA" else "A"
    # Suffix lengths to reveal, from just below the cut to the full name.
    reveal = list(range(cut_len + 1, len(labels)))  # intermediate lengths
    if len(reveal) > max_iterations:
        # Collapse: keep the last max_iterations reveals; the first
        # query jumps straight to the longest collapsed suffix.
        reveal = reveal[len(reveal) - max_iterations :]
    queries = [
        Query(_fqdn(labels[len(labels) - n :]), intermediate_qtype, final=False)
        for n in reveal
    ]
    queries.append(Query(_fqdn(labels), qtype, final=True))
    return queries


def next_after_response(
    plan: list[Query],
    index: int,
    rcode: str,
    *,
    strict: bool = False,
    has_answer: bool = False,
) -> Query | None:
    """Decide the next query after answering ``plan[index]``.

    Returns ``None`` when resolution is finished (the final query was
    answered, or strict mode treats a minimised NXDOMAIN as terminal).
    In relaxed mode an NXDOMAIN/empty answer to a minimised query only
    means that authority does not know the intermediate name; RFC 9156
    section 2.3 says to continue revealing labels regardless.
    """
    if not 0 <= index < len(plan):
        raise MinimisationError("response index outside the plan")
    current = plan[index]
    if current.final:
        return None
    rcode = rcode.upper()
    if rcode == "NXDOMAIN" and strict:
        return None
    if rcode not in {"NOERROR", "NXDOMAIN"} and not has_answer:
        # SERVFAIL/REFUSED on an intermediate name: the next authority
        # may still answer; only the final query's rcode is terminal,
        # and that is the caller's to surface.
        pass
    return plan[index + 1]
