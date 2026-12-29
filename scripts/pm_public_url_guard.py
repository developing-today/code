#!/usr/bin/env python3
"""PM stack one-public-URL guard (#1182).

Pure core of the settled boundary: pm.security.cab is the single
public dashboard front door behind Cloudflare Access (owner SSO);
the aggregator stays loopback+tailnet only; pm-service workers.dev
is health-only, non-health paths rejected before tenant-store
access; loopback/tailnet break-glass stays unaffected.
"""

from __future__ import annotations

PUBLIC_HOST = "pm.security.cab"
WORKERS_HOST = "pm-service.developing-today.workers.dev"


class GuardError(ValueError):
    pass


def decide(
    *,
    host,
    path,
    access_identity=None,
    owner=None,
    via_tailnet=False,
    via_loopback=False,
):
    """Return (allow, reason). Deny is decided before tenant access."""
    if not host or not path.startswith("/"):
        raise GuardError("host and absolute path required")
    if host == WORKERS_HOST:
        if path == "/health":
            return True, "deploy health check"
        return False, "workers.dev is health-only; denied pre-tenant-store"
    if via_loopback or via_tailnet:
        return True, "break-glass loopback/tailnet path"
    if host == PUBLIC_HOST:
        if owner and access_identity == owner:
            return True, "Cloudflare Access owner identity"
        return False, "denied before Access login / non-owner identity"
    return False, "aggregator is not directly routed publicly"


def audit(routes):
    """routes: list of decide() kwargs; flag any public bypass."""
    findings = []
    for r in routes:
        allow, reason = decide(**r)
        if (
            allow
            and r["host"] not in (PUBLIC_HOST, WORKERS_HOST)
            and not (r.get("via_tailnet") or r.get("via_loopback"))
        ):
            findings.append(f"public bypass: {r['host']}{r['path']}")
        if allow and r["host"] == WORKERS_HOST and r["path"] != "/health":
            findings.append(f"workers.dev non-health allowed: {r['path']}")
    return findings


if __name__ == "__main__":
    assert decide(host=WORKERS_HOST, path="/api")[0] is False
    assert decide(
        host=PUBLIC_HOST, path="/today", access_identity="drew", owner="drew"
    )[0]
    print("pm_public_url_guard self-check ok")
