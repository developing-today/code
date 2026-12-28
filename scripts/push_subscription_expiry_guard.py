#!/usr/bin/env python3
"""Push subscription expiry/rotation hygiene guard (#14048, lane NW slice).

Pure record validator: validate(record) returns named findings; empty = pass.
Umbrella stays open for live wiring.
"""

import sys


def validate(record):
    f = []
    if not isinstance(record, dict):
        return ["record-not-object"]
    subs = record.get("subscriptions")
    if not isinstance(subs, list) or not subs:
        return ["no-subscriptions-recorded"]
    now = record.get("now_epoch")
    if not isinstance(now, (int, float)):
        f.append("now-unknown")
    seen = set()
    for s in subs:
        if not isinstance(s, dict):
            f.append("subscription-not-object")
            continue
        ep = s.get("endpoint_id")
        if not ep:
            f.append("endpoint-id-missing")
        elif ep in seen:
            f.append("duplicate-endpoint")
        seen.add(ep)
        exp = s.get("expires_epoch")
        if exp is None:
            f.append("expiry-unknown")
        elif (
            isinstance(now, (int, float)) and exp <= now and s.get("state") == "active"
        ):
            f.append("expired-subscription-still-active")
        if s.get("state") == "gone" and not s.get("pruned"):
            f.append("gone-subscription-not-pruned")
        if s.get("rotated") and not s.get("old_endpoint_retired"):
            f.append("rotation-old-endpoint-not-retired")
        if s.get("last_delivery_ok") is False and not s.get("failure_named"):
            f.append("delivery-failure-unnamed")
    if record.get("registry_empty") and not record.get("dark_alert_raised"):
        f.append("empty-registry-no-alert")
    return f


GOOD = {
    "now_epoch": 100,
    "subscriptions": [{"endpoint_id": "a", "expires_epoch": 200, "state": "active"}],
}


def main():
    findings = validate(GOOD)
    if findings:
        print("FAIL", findings)
        return 1
    print("push_subscription_expiry_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
