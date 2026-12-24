#!/usr/bin/env python3
"""CF-5b (#14968): M4 ledger surfaces hosted — freshness guard core.

Bounded slice: the fail-closed policy a hosted ledger surface
(/alerts, /notifications, /dns, /comments) must satisfy before it may
serve. No tier renders invented data to fill a gap (#14065 rule): every
surface shows its data-plane freshness, stale data is named stale, and
a surface with unknown freshness does not serve as if current.
"""

from __future__ import annotations

SURFACES = ("alerts", "notifications", "dns", "comments")
MAX_FRESHNESS_SECONDS = 900


def check_surface(surface: dict) -> list[str]:
    findings: list[str] = []
    name = surface.get("name")
    if name not in SURFACES:
        findings.append(f"unknown-surface:{name}")
        return findings
    if not surface.get("data_plane"):
        findings.append(f"{name}:missing-data-plane")
    age = surface.get("freshness_age_seconds")
    if age is None:
        findings.append(f"{name}:freshness-unknown")
    elif not isinstance(age, (int, float)) or age < 0:
        findings.append(f"{name}:freshness-invalid")
    elif age > MAX_FRESHNESS_SECONDS and not surface.get("stale_banner"):
        findings.append(f"{name}:stale-without-banner")
    if surface.get("invents_data_on_gap"):
        findings.append(f"{name}:invents-data-on-gap")
    for field in ("moved", "stayed", "deploy_rollback"):
        if not surface.get(field):
            findings.append(f"{name}:missing-record-{field}")
    return findings


def check_wave(
    surfaces: list[dict],
    *,
    write_amp_checked: bool,
    push_s4_landed: bool,
    preferences_redirect_live: bool,
) -> list[str]:
    findings: list[str] = []
    seen = {s.get("name") for s in surfaces}
    for name in SURFACES:
        if name not in seen:
            findings.append(f"missing-surface:{name}")
    if len(seen) != len(surfaces):
        findings.append("duplicate-surface")
    for surface in surfaces:
        findings.extend(check_surface(surface))
    if not write_amp_checked:
        findings.append("write-amplification-check-not-recorded")
    if preferences_redirect_live and not push_s4_landed:
        findings.append("preferences-redirect-before-14084-s4")
    return findings


def _good(name: str) -> dict:
    return {
        "name": name,
        "data_plane": "fleet-platform-turso",
        "freshness_age_seconds": 60,
        "stale_banner": False,
        "invents_data_on_gap": False,
        "moved": "read path",
        "stayed": "ledger writes",
        "deploy_rollback": "version flip",
    }


def main() -> int:
    assert (
        check_wave(
            [_good(n) for n in SURFACES],
            write_amp_checked=True,
            push_s4_landed=False,
            preferences_redirect_live=False,
        )
        == []
    )
    print("ledger_surface_freshness_guard self-check ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
