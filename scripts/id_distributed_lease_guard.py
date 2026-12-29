#!/usr/bin/env python3
"""Guard for #21470: unified Jini-style distributed leasing (id-lease).

One signed, clock-skew-immune lease primitive across capabilities,
grants, sessions, and namespaces: relative wire TTL (Lease.DURATION,
never an absolute expiry the peer's clock can skew), single-round
negotiation, monotonic epoch fencing, LeaseMap batched renewal,
explicit cancellation, optional delegated renewal service. Local user
ownership and local petnames are permanently non-expiring and must
never be leased.
"""

import sys

LEASED_SCOPES = {"capability", "grant", "session", "namespace"}
NEVER_LEASED = {"local-ownership", "local-petname"}


def validate(record):
    findings = []
    if record.get("ttl_wire") != "relative-duration":
        findings.append("wire TTL is not a relative duration")
    if record.get("absolute_expiry_on_wire"):
        findings.append("absolute expiry on wire (clock-skew unsafe)")
    if not record.get("signed"):
        findings.append("lease grant not signed")
    if record.get("negotiation_rounds") != 1:
        findings.append("negotiation is not single-round")
    if not record.get("epoch_fencing_monotonic"):
        findings.append("epoch fencing not monotonic")
    if not record.get("batched_renewal"):
        findings.append("LeaseMap batched renewal missing")
    if not record.get("explicit_cancellation"):
        findings.append("explicit cancellation missing")
    scopes = set(record.get("scopes") or [])
    if not LEASED_SCOPES <= scopes:
        findings.append(f"leased scopes missing: {sorted(LEASED_SCOPES - scopes)}")
    if scopes & NEVER_LEASED:
        findings.append("local ownership/petnames must never be leased")
    ttl = record.get("ttl_seconds")
    if ttl is None or ttl <= 0:
        findings.append("lease TTL not a bounded positive duration")
    renew = record.get("renew_before_seconds")
    if renew is None or (ttl and renew >= ttl):
        findings.append("renewal not scheduled before expiry")
    if record.get("delegated_renewal") and not record.get("relay_bounded"):
        findings.append("delegated renewal service unbounded")
    if record.get("expired_lease_can_act"):
        findings.append("expired lease can still act (fencing broken)")
    return findings


def _good():
    return {
        "ttl_wire": "relative-duration",
        "absolute_expiry_on_wire": False,
        "signed": True,
        "negotiation_rounds": 1,
        "epoch_fencing_monotonic": True,
        "batched_renewal": True,
        "explicit_cancellation": True,
        "scopes": ["capability", "grant", "session", "namespace"],
        "ttl_seconds": 300,
        "renew_before_seconds": 60,
        "delegated_renewal": True,
        "relay_bounded": True,
        "expired_lease_can_act": False,
    }


def main():
    assert validate(_good()) == []
    bad = dict(_good(), scopes=_good()["scopes"] + ["local-petname"])
    assert validate(bad), "leasing local petnames must be flagged"
    print("id_distributed_lease_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
