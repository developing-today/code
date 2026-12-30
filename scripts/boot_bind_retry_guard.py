#!/usr/bin/env python3
"""Boot bind retry guard (#15533, lane PG slice).

Queue-broker/laptop-agent bind at boot must wait for the Tailscale
address with bounded backoff: no 0.0.0.0 fallback, no readiness before
bind, exhausted retries named. Pure validator; umbrella stays open
for live host proof.
"""

import sys


def validate(r):
    f = []
    if not isinstance(r, dict):
        return ["record-not-object"]
    if r.get("bound") is True and r.get("address_assigned") is not True:
        f.append("bound-before-address")
    if r.get("bind_addr") in ("0.0.0.0", "::", ""):
        f.append("bind-any-fallback")
    att, mx = r.get("attempts"), r.get("max_attempts")
    if not isinstance(mx, int) or isinstance(mx, bool) or mx <= 0 or mx > 60:
        f.append("max-attempts-unbounded")
    if isinstance(att, int) and isinstance(mx, int) and att > mx:
        f.append("attempts-over-bound")
    bo = r.get("backoff_s")
    if not isinstance(bo, (int, float)) or isinstance(bo, bool) or bo <= 0 or bo > 60:
        f.append("backoff-unbounded")
    if r.get("readiness_reported") is True and r.get("bound") is not True:
        f.append("readiness-before-bind")
    if (
        isinstance(att, int)
        and isinstance(mx, int)
        and att >= mx
        and r.get("bound") is not True
        and r.get("failure_named") is not True
    ):
        f.append("exhausted-unnamed")
    if r.get("crash_loop") is not False:
        f.append("crash-loop")
    return f


GOOD = {
    "bound": True,
    "address_assigned": True,
    "bind_addr": "100.99.113.103",
    "attempts": 3,
    "max_attempts": 30,
    "backoff_s": 5,
    "readiness_reported": True,
    "failure_named": True,
    "crash_loop": False,
}


def main():
    x = validate(GOOD)
    if x:
        print("FAIL", x)
        return 1
    print("boot_bind_retry_guard self-check PASS")
    return 0


if __name__ == "__main__":
    sys.exit(main())
