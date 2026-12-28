#!/usr/bin/env python3
"""Guard: public mirror explicit, allowlisted, operation-scoped (#9499)."""

import sys

PRIVATE = {"private", "secret", "token", "password", "email"}


def validate(rec):
    f = []
    if rec.get("default") != "deny":
        f.append("mirror default is not deny")
    entries = rec.get("allowlist") or []
    if not entries:
        f.append("allowlist empty/missing")
    for e in entries:
        if e.get("operation") in (None, "*", "all"):
            f.append("allowlist entry not operation-scoped")
        fields = e.get("fields") or []
        if not fields or "*" in fields:
            f.append("allowlist entry fields missing/wildcard")
        bad = PRIVATE & {str(x).lower() for x in fields}
        if bad:
            f.append(f"private fields mirrored: {sorted(bad)}")
        if not e.get("expires_at") and not e.get("review_at"):
            f.append("allowlist entry has no expiry/review")
        if e.get("revoked") and e.get("mirrored_after_revoke"):
            f.append("mirrored after revocation")
    if not rec.get("audit_log"):
        f.append("mirror audit log missing")
    if rec.get("mirrored_unlisted"):
        f.append("unlisted item mirrored")
    return f


GOOD = {
    "default": "deny",
    "audit_log": True,
    "mirrored_unlisted": False,
    "allowlist": [
        {
            "operation": "publish_status",
            "fields": ["id", "state"],
            "review_at": "2027-01-01",
            "revoked": False,
        }
    ],
}

if __name__ == "__main__":
    assert validate(GOOD) == [], validate(GOOD)
    print("public_mirror_allowlist_guard self-check OK")
