#!/usr/bin/env python3
"""Guard for provider model-list surfacing gaps (code#1241).

A provider resource can return every provider with zero models while
the config catalog carries the full list: the data exists, the
resource does not surface it, and the picker warning reads as "no
models configured". This pure core distinguishes that surfacing
defect from a genuinely empty catalog, a picker that fails to list
surfaced models, and an unchecked account-access state.
"""


def evaluate(state):
    """Return finding codes for a model-discovery state dict.

    Keys: providers (list of {"name", "models"}),
    config_catalog_models (int), picker_models (int),
    account_checked (bool|None).
    """
    findings = []
    providers = state.get("providers") or []
    catalog = state.get("config_catalog_models")
    picker = state.get("picker_models")
    counts = []
    for p in providers:
        m = p.get("models") if isinstance(p, dict) else None
        if not isinstance(m, int) or isinstance(m, bool) or m < 0:
            findings.append("malformed-provider-model-count")
        else:
            counts.append(m)
    if not isinstance(catalog, int) or isinstance(catalog, bool) or catalog < 0:
        findings.append("malformed-catalog-count")
        catalog = 0
    surfaced = sum(counts)
    if providers and surfaced == 0 and catalog > 0:
        findings.append("provider-models-not-surfaced")
    elif providers and surfaced == 0 and catalog == 0:
        findings.append("no-models-configured")
    if isinstance(picker, int) and picker == 0 and surfaced > 0:
        findings.append("picker-not-listing-surfaced-models")
    if not state.get("account_checked"):
        findings.append("account-access-unchecked")
    return findings


def _self_check():
    ok = {
        "providers": [{"name": "a", "models": 3}],
        "config_catalog_models": 3,
        "picker_models": 3,
        "account_checked": True,
    }
    assert evaluate(ok) == []
    gap = {**ok, "providers": [{"name": "a", "models": 0}], "picker_models": 0}
    assert evaluate(gap) == ["provider-models-not-surfaced"]
    print("model_list_gap_guard self-check ok")


if __name__ == "__main__":
    _self_check()
