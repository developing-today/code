#!/usr/bin/env python3
"""#9209 leases/fencing — renewal & expiry angle (lane MO, 2026-12-24)."""


def validate(r):
    f = []
    if not r.get("lease_token"):
        f.append("missing lease token")
    if r.get("fencing") is None or r.get("fencing", 0) < 1:
        f.append("fencing counter must be >=1")
    if r.get("prev_fencing") is not None and r.get("fencing", 0) <= r["prev_fencing"]:
        f.append("fencing counter not monotonic")
    if r.get("now") is None or r.get("expires_at") is None:
        f.append("missing now/expires_at")
    elif r["now"] >= r["expires_at"] and r.get("action") in (
        "complete",
        "write",
        "renew",
    ):
        f.append("expired lease cannot act")
    if (
        r.get("action") == "renew"
        and r.get("now") is not None
        and r.get("expires_at") is not None
        and r["expires_at"] - r["now"] <= 0
    ):
        f.append("renewal after expiry refused; re-claim instead")
    if r.get("action") == "steal" and not r.get("expired_beyond_grace"):
        f.append("steal only after expiry plus grace")
    if not r.get("session_id"):
        f.append("missing session id")
    if r.get("heartbeat_age_s") is None or r["heartbeat_age_s"] > r.get(
        "heartbeat_bound_s", 300
    ):
        f.append("heartbeat stale or unbounded")
    if r.get("ownership_conflated"):
        f.append("ownership/execution/GitHub state must stay distinct")
    return f


GOOD = dict(
    lease_token="lt-1",
    fencing=4,
    prev_fencing=3,
    now=100,
    expires_at=400,
    action="renew",
    session_id="s-1",
    heartbeat_age_s=20,
    heartbeat_bound_s=300,
)


def main():
    assert validate(dict(GOOD)) == [], validate(dict(GOOD))
    print("SELF-CHECK-PASS")


if __name__ == "__main__":
    main()
