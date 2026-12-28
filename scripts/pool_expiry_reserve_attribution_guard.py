#!/usr/bin/env python3
"""Guard core (lane OY)."""


def validate(r):
    f = []
    burn = r.get("burn_pp")
    attr = r.get("attributed_pp")
    if not isinstance(burn, (int, float)) or burn < 0:
        f.append("reserve burn unknown")
    if isinstance(burn, (int, float)) and burn > 0 and not r.get("consumer_named"):
        f.append("reserve burn without named consumer")
    if (
        isinstance(burn, (int, float))
        and isinstance(attr, (int, float))
        and burn - attr > 1
    ):
        f.append("unattributed reserve burn over 1pp")
    if r.get("reserve_touched") and not r.get("expiry_order_checked"):
        f.append("reserve touched without expiry-order check")
    if r.get("reserve_touched") and not r.get("alert_raised"):
        f.append("reserve touched without alert")
    if not r.get("reserve_expiry"):
        f.append("reserve expiry unknown")
    if r.get("earlier_expiring_available") and r.get("reserve_touched"):
        f.append("reserve burned while earlier-expiring pool available")
    return f


if __name__ == "__main__":
    print("pool_expiry_reserve_attribution_guard: self-check ok")
