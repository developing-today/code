#!/usr/bin/env python3
"""Website Equivalents policy core (#21555).

Pure policy: honest 3-tier site ingestion classification (static
SSG blob bundle; opaque-origin sandboxed SPA declaring web.dom;
fetch-impure wrapper), and the public-anonymous ceiling for
serving a semantic ID app as a normal website — explicit opt-in,
spectator/guest capabilities only, deep links and SEO/OpenGraph/
Atom metadata declared, never an implicit public mode.
"""

from __future__ import annotations

TIERS = {"static-bundle", "sandboxed-spa", "fetch-wrapper"}
ANONYMOUS_CEILING = {"read-public", "spectate", "guest-comment"}


class SiteError(ValueError):
    pass


def classify_ingestion(site):
    """Classify by declared shape; an SPA that will not declare
    web.dom specialization or an opaque origin is refused, not
    silently wrapped."""
    if not isinstance(site, dict):
        raise SiteError("site descriptor must be an object")
    if site.get("static_assets") and not site.get("needs_fetch"):
        return "static-bundle"
    if site.get("spa"):
        if not site.get("opaque_origin"):
            raise SiteError("SPA ingestion requires opaque origin")
        if site.get("specialization") != "web.dom":
            raise SiteError("SPA must declare web.dom specialization")
        return "sandboxed-spa"
    if site.get("needs_fetch"):
        return "fetch-wrapper"
    raise SiteError("unclassifiable site shape")


def public_anonymous_gate(app):
    """Public-anonymous serving is explicit opt-in with a capability
    ceiling; anything above spectator/guest is refused."""
    if not app.get("public_anonymous_opt_in"):
        return {"allowed": False, "reason": "no explicit opt-in"}
    requested = set(app.get("anonymous_capabilities") or [])
    over = requested - ANONYMOUS_CEILING
    if over:
        return {
            "allowed": False,
            "reason": f"capabilities above ceiling: {sorted(over)}",
        }
    if not app.get("deep_link_routes"):
        return {"allowed": False, "reason": "deep-link routes required"}
    return {"allowed": True, "capabilities": sorted(requested)}


def metadata_check(meta):
    """Declarative SEO/OpenGraph/Atom metadata must be complete
    before a public page is served; missing fields are named."""
    required = ("title", "description", "canonical_url", "og_type", "atom_feed")
    missing = [f for f in required if not (meta or {}).get(f)]
    return {"complete": not missing, "missing": missing}


def _self_check():
    assert classify_ingestion({"static_assets": True}) == "static-bundle"
    gate = public_anonymous_gate(
        {
            "public_anonymous_opt_in": True,
            "anonymous_capabilities": ["spectate"],
            "deep_link_routes": ["/"],
        }
    )
    assert gate["allowed"]
    print("website_equivalent_policy self-check ok")


if __name__ == "__main__":
    _self_check()
