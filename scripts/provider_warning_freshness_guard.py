#!/usr/bin/env python3
"""Guard core for #1241: provider warnings must stay fresh and attributed.

A provider warning (e.g. "models empty via API") is only useful while the
condition holds. This guard names: warnings with no provider attribution,
duplicate warnings for the same provider+kind, stale warnings still shown
after the provider recovered (models non-empty), warnings with no
first/last-seen stamps, and the silent gap — a provider with an empty model
list and no warning at all.
"""

from __future__ import annotations


def evaluate(providers: list[dict], warnings: list[dict]) -> list[str]:
    findings: list[str] = []
    seen: set[tuple[str, str]] = set()
    warned: set[str] = set()
    by_id = {p.get("id"): p for p in providers}
    for w in warnings:
        pid = w.get("provider_id")
        kind = w.get("kind", "")
        if not pid:
            findings.append("warning without provider attribution")
            continue
        warned.add(pid)
        key = (pid, kind)
        if key in seen:
            findings.append(f"duplicate warning {kind!r} for provider {pid}")
        seen.add(key)
        if not w.get("first_seen") or not w.get("last_seen"):
            findings.append(f"warning {kind!r} for {pid} lacks first/last-seen stamps")
        prov = by_id.get(pid)
        if prov is None:
            findings.append(f"warning {kind!r} names unknown provider {pid}")
        elif kind == "models-empty" and prov.get("model_count", 0) > 0:
            findings.append(f"stale models-empty warning for {pid}: models recovered")
    for p in providers:
        if p.get("model_count", 0) == 0 and p.get("id") not in warned:
            findings.append(
                f"provider {p.get('id')} has empty model list and no warning"
            )
    return findings


def self_check() -> None:
    ok_p = [{"id": "t3", "model_count": 0}]
    ok_w = [
        {
            "provider_id": "t3",
            "kind": "models-empty",
            "first_seen": "2026-12-24T00:00:00Z",
            "last_seen": "2026-12-24T01:00:00Z",
        }
    ]
    assert evaluate(ok_p, ok_w) == []
    assert evaluate([{"id": "t3", "model_count": 0}], [])
    print("provider_warning_freshness_guard self-check OK")


if __name__ == "__main__":
    self_check()
