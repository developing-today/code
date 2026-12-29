#!/usr/bin/env python3
"""#9456 DST-06 cross-target fixture and canonical order hash; same fixture hashes identically across targets, order canonical, tie-break deterministic, hash version pinned, divergence named."""


def evaluate(s):
    f = []
    if not s.get("fixture_shared_cross_target"):
        f.append("fixture-not-shared")
    if not s.get("canonical_order_defined"):
        f.append("order-not-canonical")
    if not s.get("tie_break_deterministic"):
        f.append("tie-break-nondeterministic")
    if not s.get("hash_version_pinned"):
        f.append("hash-version-unpinned")
    if not s.get("cross_target_hash_equal"):
        f.append("cross-target-hash-diverges")
    if not s.get("divergence_named"):
        f.append("divergence-unnamed")
    if not s.get("locale_independent"):
        f.append("locale-dependent-order")
    if s.get("float_order_dependence"):
        f.append("float-order-dependence")
    return f


OK = {
    "fixture_shared_cross_target": True,
    "canonical_order_defined": True,
    "tie_break_deterministic": True,
    "hash_version_pinned": True,
    "cross_target_hash_equal": True,
    "divergence_named": True,
    "locale_independent": True,
    "float_order_dependence": False,
}


def _self_check():
    assert evaluate(OK) == []
    assert "fixture-not-shared" in evaluate(dict(OK, fixture_shared_cross_target=False))
    print("canonical_order_hash_guard self-check OK")


if __name__ == "__main__":
    _self_check()
