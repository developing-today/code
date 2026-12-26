#!/usr/bin/env python3
"""Capability-certification exception policy (#22110, IDEA-0059).

Exceptions to capability certification exist only as policy with
records, never as a bypass: an uncertified provider may be admitted
only under a recorded exception naming the capability, the provider,
a reason, an approver distinct from the requester, and an expiry.
Expired, revoked, over-broad (wildcard) or self-approved exceptions
admit nothing, and every admission under an exception is audited.
Pure policy core; host wiring remains on #22110.
"""

import sys

MAX_EXCEPTION_SECONDS = 90 * 86400


class ExceptionPolicy:
    def __init__(self, max_seconds=MAX_EXCEPTION_SECONDS):
        if max_seconds <= 0:
            raise ValueError("max_seconds must be positive")
        self.max_seconds = max_seconds
        self._records = {}
        self.audit = []

    def grant(
        self,
        exc_id,
        provider,
        capability,
        reason,
        requester,
        approver,
        granted_at,
        expires_at,
    ):
        if not all([exc_id, provider, capability, reason, requester, approver]):
            return False, "missing field"
        if "*" in provider or "*" in capability:
            return False, "wildcard exceptions are a bypass, refused"
        if approver == requester:
            return False, "self-approved exception refused"
        if expires_at <= granted_at:
            return False, "expiry must be after grant"
        if expires_at - granted_at > self.max_seconds:
            return False, "exception exceeds maximum lifetime"
        if exc_id in self._records and not self._records[exc_id]["revoked"]:
            return False, "exception id already live"
        self._records[exc_id] = {
            "provider": provider,
            "capability": capability,
            "reason": reason,
            "requester": requester,
            "approver": approver,
            "granted_at": granted_at,
            "expires_at": expires_at,
            "revoked": False,
        }
        return True, "granted"

    def revoke(self, exc_id, now):
        rec = self._records.get(exc_id)
        if rec is None or rec["revoked"]:
            return False, "no live exception"
        rec["revoked"] = True
        rec["revoked_at"] = now
        return True, "revoked"

    def admit(self, provider, capability, certified, now):
        """Certified providers admit directly; others need a live,
        exact-match exception record, and the use is audited."""
        if certified:
            return True, "certified"
        for exc_id, rec in self._records.items():
            if (
                not rec["revoked"]
                and rec["provider"] == provider
                and rec["capability"] == capability
                and rec["granted_at"] <= now < rec["expires_at"]
            ):
                self.audit.append(
                    {
                        "exception": exc_id,
                        "provider": provider,
                        "capability": capability,
                        "at": now,
                    }
                )
                return True, "exception:" + exc_id
        return False, "uncertified and no live exception"

    def expiring(self, now, within):
        return sorted(
            eid
            for eid, r in self._records.items()
            if not r["revoked"] and now < r["expires_at"] <= now + within
        )


def _self_check():
    p = ExceptionPolicy()
    assert p.grant("e1", "prov", "cap", "why", "a", "b", 0, 100)[0]
    assert p.admit("prov", "cap", False, 50)[0]
    assert not p.admit("prov", "cap", False, 100)[0]
    assert not p.grant("e2", "*", "cap", "why", "a", "b", 0, 100)[0]
    print("cert_exception_policy self-check ok")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
