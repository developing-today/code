#!/usr/bin/env python3
"""PM tunnel failover guard (#14944, lane PG slice).

Front-door tunnel tier: Cloudflare tunnel primary, Tailscale DNS
fallback; probe before failover, never both serving writes, failback
hysteresis and bounded DNS TTL. Pure validator; umbrella stays open
for live deployment.
"""

import sys


def validate(r):
    f = []
    if not isinstance(r, dict):
        return ["record-not-object"]
    serving = r.get("serving")
    if serving not in ("cloudflare", "tailscale"):
        f.append("serving-tier-invalid")
    if r.get("writes_on_both") is not False:
        f.append("split-brain-writes")
    if serving == "tailscale" and r.get("probe_before_failover") is not True:
        f.append("failover-unprobed")
    if serving == "tailscale" and r.get("primary_healthy") is True:
        f.append("failover-while-primary-healthy")
    if serving == "tailscale" and not r.get("failover_reason"):
        f.append("failover-reason-missing")
    h = r.get("failback_hysteresis_s")
    if not isinstance(h, (int, float)) or isinstance(h, bool) or h < 60:
        f.append("failback-hysteresis-missing")
    ttl = r.get("dns_ttl_s")
    if (
        not isinstance(ttl, (int, float))
        or isinstance(ttl, bool)
        or ttl <= 0
        or ttl > 300
    ):
        f.append("dns-ttl-unbounded")
    if r.get("fallback_authenticated") is not True:
        f.append("fallback-unauthenticated")
    return f


GOOD = {
    "serving": "cloudflare",
    "writes_on_both": False,
    "probe_before_failover": True,
    "primary_healthy": True,
    "failover_reason": "primary-down",
    "failback_hysteresis_s": 300,
    "dns_ttl_s": 60,
    "fallback_authenticated": True,
}


def main():
    x = validate(GOOD)
    if x:
        print("FAIL", x)
        return 1
    print("pm_tunnel_failover_guard self-check PASS")
    return 0


if __name__ == "__main__":
    sys.exit(main())
