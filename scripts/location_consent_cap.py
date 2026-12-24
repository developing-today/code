#!/usr/bin/env python3
"""Location capabilities with per-use consent (#22127, IDEA-0074).

`loc.*` capabilities carry an accuracy ceiling and per-use consent
as part of the capability itself: a grant names the coarsest
accuracy it may return, consent is consumed per use (a standing
grant never silently becomes continuous tracking), consent expires,
and returned fixes are coarsened to the ceiling before the caller
sees them. Pure policy core; provider wiring remains on #22127.
"""
import sys

# Accuracy tiers, coarsest last: name -> grid size in metres.
TIERS = {"precise": 10, "street": 100, "neighbourhood": 1000,
         "city": 10000}
ORDER = ["precise", "street", "neighbourhood", "city"]


class LocationGrant:
    def __init__(self, holder, ceiling, uses, expires_at):
        if ceiling not in TIERS:
            raise ValueError("unknown accuracy tier")
        if uses <= 0:
            raise ValueError("uses must be positive")
        self.holder = holder
        self.ceiling = ceiling
        self.uses_left = uses
        self.expires_at = expires_at
        self.audit = []

    def use(self, requested_tier, lat_m, lon_m, now):
        """One consented use. Returns (True, (tier, lat, lon)) with
        coordinates coarsened to the ceiling grid, or (False, why).
        Refusals do not consume consent."""
        if requested_tier not in TIERS:
            return False, "unknown accuracy tier"
        if ORDER.index(requested_tier) < ORDER.index(self.ceiling):
            return False, "requested accuracy exceeds grant ceiling"
        if now >= self.expires_at:
            return False, "consent expired"
        if self.uses_left <= 0:
            return False, "consent exhausted; per-use grant spent"
        self.uses_left -= 1
        grid = TIERS[self.ceiling]
        coarsened = (int(lat_m // grid) * grid,
                     int(lon_m // grid) * grid)
        self.audit.append({"holder": self.holder, "tier": self.ceiling,
                           "at": now})
        return True, (self.ceiling, coarsened[0], coarsened[1])


def _self_check():
    g = LocationGrant("app", "city", 1, 100)
    ok, fix = g.use("city", 123456, 654321, 10)
    assert ok and fix == ("city", 120000, 650000)
    assert not g.use("city", 0, 0, 10)[0]
    assert not LocationGrant("a", "city", 1, 100).use("precise", 0, 0, 1)[0]
    print("location_consent_cap self-check ok")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
