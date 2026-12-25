#!/usr/bin/env python3
"""Registrar/DNS per-domain classification (#8808).

Pure core of Drew's 2026-11-06 ruling: no wholesale Cloudflare
Registrar move; Porkbun stays the deliberate default layer; some
domains may move DNS hosting to Cloudflare, a subset may fully
transfer. This prepares the classification Drew picks from; it
never performs a move and every recommendation needs his pick.
"""

from __future__ import annotations

RECOMMENDATIONS = {"stay-porkbun", "move-dns-cloudflare", "full-transfer"}


class ClassificationError(ValueError):
    pass


def classify(domain):
    name = domain.get("name")
    if not name or "." not in name:
        raise ClassificationError("domain needs a qualified name")
    registrar, dns = domain.get("registrar"), domain.get("dns_host")
    if not registrar or not dns:
        raise ClassificationError(f"{name}: registrar + DNS host required")
    if domain.get("needs_cloudflare_features") and dns != "cloudflare":
        rec, why = (
            "move-dns-cloudflare",
            "needs Cloudflare DNS features; registrar layer kept",
        )
    elif domain.get("transfer_benefit") and domain.get("lock_in_accepted"):
        rec, why = (
            "full-transfer",
            "named transfer benefit with lock-in explicitly accepted",
        )
    else:
        rec, why = (
            "stay-porkbun",
            "Porkbun is the deliberate default layer (2026-11-06 ruling)",
        )
    return {
        "name": name,
        "registrar": registrar,
        "dns_host": dns,
        "recommendation": rec,
        "reason": why,
        "drew_pick": domain.get("drew_pick"),
    }


def classification(register):
    rows = [classify(d) for d in register]
    names = [r["name"] for r in rows]
    if len(names) != len(set(names)):
        raise ClassificationError("duplicate domain in register")
    return rows


def ready_to_execute(rows):
    """Moves execute only where Drew recorded a pick matching a row."""
    out = []
    for r in rows:
        if r["recommendation"] not in RECOMMENDATIONS:
            raise ClassificationError("unknown recommendation")
        if r.get("drew_pick") and r["drew_pick"] != "stay-porkbun":
            if r["drew_pick"] not in RECOMMENDATIONS:
                raise ClassificationError("unknown Drew pick")
            out.append(r["name"])
    return out


if __name__ == "__main__":
    rows = classification(
        [{"name": "a.example", "registrar": "porkbun", "dns_host": "porkbun"}]
    )
    assert rows[0]["recommendation"] == "stay-porkbun"
    assert ready_to_execute(rows) == []
    print("registrar_classification self-check ok")
