#!/usr/bin/env python3
"""Guard (#13950): embedded secrets client fallback and parity discipline."""


def validate(r):
    f = []
    if not (r.get("default_on") is False):
        f.append("embedded access must be opt-in, not default-on")
    if not (r.get("cli_fallback") is True):
        f.append("external CLI fallback must remain available")
    if not (r.get("parity_tested") is True):
        f.append("embedded/CLI parity must be tested")
    if not (r.get("skew_named") is True):
        f.append("version skew must be named, not silent")
    if not (r.get("path_failure_named") is True):
        f.append("PATH resolution failure must be named")
    if not (r.get("secret_values_logged") is False):
        f.append("secret values must never be logged")
    if not (r.get("store_selection_explicit") is True):
        f.append("store selection must be explicit per node")
    if not (bool(r.get("rollback_pin"))):
        f.append("rollback pin must be recorded")
    return f


GOOD = {
    "default_on": False,
    "cli_fallback": True,
    "parity_tested": True,
    "skew_named": True,
    "path_failure_named": True,
    "secret_values_logged": False,
    "store_selection_explicit": True,
    "rollback_pin": "fleet-static-abc1234",
}

if __name__ == "__main__":
    bad = validate(GOOD)
    assert not bad, bad
    print("embedded_secrets_fallback_guard: self-check PASS")
