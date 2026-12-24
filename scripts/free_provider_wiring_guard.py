#!/usr/bin/env python3
"""Free-provider wiring guard (#13677).

Free models sit in front wherever they can be used. A provider that is
disabled while carrying catalogued free models, a paid leg ordered
ahead of a usable free leg, sensitive volume routed to a free route
whose prompts may be logged, a credential recorded by value instead of
by name, an unrecorded quota scope (per-model vs shared), or an
expiring key with no rotation plan are all named. Pure stdlib.
"""

from __future__ import annotations


def check_free_wiring(providers, pools):
    """providers: [{name, disabled, free_models, credential_ref,
    credential_value?, quota_scope, logs_prompts, key_expires?,
    rotation_plan?}]; pools: [{name, legs:[{provider, free,
    sensitive_ok}]}] legs in routing order. Sorted findings."""
    findings = []
    by = {p.get("name"): p for p in providers}
    for p in providers:
        name = p.get("name")
        if p.get("disabled") and p.get("free_models"):
            findings.append(f"disabled-with-free-models:{name}")
        if p.get("credential_value"):
            findings.append(f"credential-by-value:{name}")
        if p.get("free_models") and not p.get("credential_ref"):
            findings.append(f"missing-credential-ref:{name}")
        if p.get("free_models") and p.get("quota_scope") not in ("per-model", "shared"):
            findings.append(f"quota-scope-unrecorded:{name}")
        if p.get("key_expires") and not p.get("rotation_plan"):
            findings.append(f"expiring-key-no-rotation:{name}")
    for pool in pools:
        seen_paid = False
        for leg in pool.get("legs", []):
            prov = by.get(leg.get("provider"), {})
            if leg.get("free"):
                if seen_paid:
                    findings.append(
                        f"paid-before-free:{pool.get('name')}:{leg.get('provider')}"
                    )
                if prov.get("disabled"):
                    findings.append(
                        f"free-leg-disabled:{pool.get('name')}:{leg.get('provider')}"
                    )
                if prov.get("logs_prompts") and leg.get("sensitive_ok"):
                    findings.append(
                        f"sensitive-to-logging-free-route:{pool.get('name')}:{leg.get('provider')}"
                    )
            else:
                seen_paid = True
    return sorted(set(findings))


def _self_check():
    prov = [
        {
            "name": "sambanova",
            "free_models": ["m"],
            "credential_ref": "sambanova.api-key",
            "quota_scope": "shared",
        }
    ]
    pools = [{"name": "coder", "legs": [{"provider": "sambanova", "free": True}]}]
    assert check_free_wiring(prov, pools) == []
    bad = [dict(prov[0], disabled=True, credential_value="x", quota_scope=None)]
    f = check_free_wiring(bad, pools)
    assert (
        "disabled-with-free-models:sambanova" in f
        and "credential-by-value:sambanova" in f
    )
    print("free_provider_wiring_guard self-check ok")


if __name__ == "__main__":
    _self_check()
