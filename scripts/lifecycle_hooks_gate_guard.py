#!/usr/bin/env python3
"""#10192 ordered lifecycle hooks + fixed acceptance gate — bounded guard slice (lane MC, 2026-12-24)."""

ORDER = ["prepare", "validate", "authorize", "commit", "outbox"]


def validate(r):
    f = []
    if r.get("hook_order") != ORDER:
        f.append("hook order must be prepare/validate/authorize/commit/outbox")
    if not r.get("signed"):
        f.append("unsigned object admitted")
    if not r.get("validated"):
        f.append("unvalidated object admitted")
    if r.get("replayed"):
        f.append("replayed object admitted")
    if not r.get("tenant_authorized"):
        f.append("unauthorized tenant admitted")
    if r.get("policy_revoked") and r.get("committed"):
        f.append("revoked policy still committed")
    if r.get("local_producer") and not r.get("signed_before_admission"):
        f.append("local producer must sign before admission")
    if r.get("reentrant"):
        f.append("reentrant hook invocation")
    if not r.get("bounded_context"):
        f.append("hook context unbounded")
    return f


GOOD = dict(
    hook_order=ORDER,
    signed=True,
    validated=True,
    replayed=False,
    tenant_authorized=True,
    policy_revoked=False,
    committed=True,
    local_producer=True,
    signed_before_admission=True,
    reentrant=False,
    bounded_context=True,
)


def main():
    assert validate(dict(GOOD)) == [], validate(dict(GOOD))
    print("SELF-CHECK-PASS")


if __name__ == "__main__":
    main()
