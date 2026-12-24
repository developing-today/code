"""RFC 8198 aggressive NSEC/NSEC3 negative-cache synthesis checks (#27161).

Oracle: RFC 8198 (aggressive use of DNSSEC-validated cache), its Appendix B
Empty Non-Terminal (ENT) distinction, and RFC 9077 negative-cache TTL
capping.  Pure decision helpers for resolver specs: they never synthesize
from unvalidated data and always fall back to normal resolution on error.
"""


def _norm(name):
    if not isinstance(name, str) or not name:
        raise ValueError("name must be a non-empty string")
    return name.rstrip(".").lower()


def _under(name, apex):
    return name == apex or name.endswith("." + apex)


def negative_response(qname, existing, apex):
    """Classify a name against the zone's existing names.

    Returns "exists", "ent" (Empty Non-Terminal: the name itself has no
    records but a descendant does, so the correct answer is NOERROR with
    no data, never NXDOMAIN), or "nxdomain".
    """
    q, a = _norm(qname), _norm(apex)
    if not _under(q, a):
        raise ValueError(f"{qname!r} is not under apex {apex!r}")
    names = {_norm(n) for n in existing}
    if q in names:
        return "exists"
    if any(n.endswith("." + q) for n in names):
        return "ent"
    return "nxdomain"


def cap_negative_ttl(soa_ttl, soa_minimum):
    """RFC 9077: negative-cache TTL is min(SOA TTL, SOA MINIMUM)."""
    for value in (soa_ttl, soa_minimum):
        if not isinstance(value, int) or isinstance(value, bool) or value < 0:
            raise ValueError("TTL values must be non-negative integers")
    return min(soa_ttl, soa_minimum)


def synthesis_decision(*, validated, proof_complete, lookup_error=False,
                       classification="nxdomain"):
    """Decide whether a negative answer may be synthesized from cache.

    Any lookup error, unvalidated data, or incomplete NSEC/NSEC3 proof
    mandates fallback to normal resolution (RFC 8198 section 5).  An ENT
    classification synthesizes NOERROR/no-data, not NXDOMAIN.
    """
    if lookup_error or not validated or not proof_complete:
        return "fallback"
    if classification == "ent":
        return "synthesize_ent"
    if classification == "nxdomain":
        return "synthesize_nxdomain"
    if classification == "exists":
        return "no_synthesis"
    raise ValueError(f"unknown classification {classification!r}")
