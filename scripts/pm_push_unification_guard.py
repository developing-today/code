#!/usr/bin/env python3
"""Guard for #14084: PM push unification.

Bounded slice: one registry, one sender, the Android app as a first-class
endpoint, responses handled centrally (Drew's 2026-11-24 ruling). A second
registry or sender, a second-class Android endpoint, per-surface response
handling, or a dark delivery path are named findings.
"""

from __future__ import annotations


def validate_push_topology(topo: dict) -> list[str]:
    findings = []
    registries = topo.get("registries", [])
    senders = topo.get("senders", [])
    if len(registries) != 1:
        findings.append(f"registry-count-not-one:{len(registries)}")
    if len(senders) != 1:
        findings.append(f"sender-count-not-one:{len(senders)}")
    endpoints = topo.get("endpoints", {})
    if endpoints.get("android") != "first-class":
        findings.append("android-not-first-class-endpoint")
    if topo.get("response_handling") != "central":
        findings.append("responses-not-handled-centrally")
    if topo.get("per_surface_registries"):
        findings.append("per-surface-registry")
    if topo.get("duplicate_send_paths"):
        findings.append("duplicate-send-path")
    return findings


def delivery_health(
    subscriptions: int, undelivered: int, sends_ledger_age_days: float
) -> list[str]:
    findings = []
    if subscriptions == 0 and undelivered > 0:
        findings.append("dark-delivery-zero-subscriptions")
    if undelivered > 0 and sends_ledger_age_days > 7:
        findings.append("dark-delivery-ledger-silent")
    if subscriptions < 0 or undelivered < 0:
        findings.append("negative-count")
    return findings


def on_endpoint_gone(remaining: int) -> str:
    """A `gone` response prunes; losing the last endpoint raises at once."""
    return "prune-and-raise" if remaining <= 1 else "prune"


def _self_check() -> None:
    good = {
        "registries": ["pm-push"],
        "senders": ["pm-push-sender"],
        "endpoints": {"android": "first-class", "web": "first-class"},
        "response_handling": "central",
    }
    assert validate_push_topology(good) == []
    assert delivery_health(0, 3, 1) == ["dark-delivery-zero-subscriptions"]
    assert on_endpoint_gone(1) == "prune-and-raise"
    print("pm_push_unification_guard self-check ok")


if __name__ == "__main__":
    _self_check()
