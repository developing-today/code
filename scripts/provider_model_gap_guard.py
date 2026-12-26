#!/usr/bin/env python3
"""Provider model-gap guard (#1241, lane OK slice).

Pure record validator: validate(record) returns named findings; empty = pass.
Umbrella stays open for the live remainder.
"""

import sys


def validate(record):
    f = []
    if not isinstance(record, dict):
        return ["record-not-object"]
    providers = record.get("providers")
    if not isinstance(providers, list) or not providers:
        f.append("provider-inventory-missing")
        providers = []
    for p in providers:
        if not isinstance(p, dict):
            f.append("provider-row-not-object")
            continue
        models = p.get("models")
        if (not isinstance(models, list) or not models) and p.get(
            "empty_reason"
        ) not in ("unconfigured", "upstream-empty", "auth-missing"):
            f.append("provider-zero-models-unexplained")
        if p.get("config_models") and not models and p.get("gap_named") is not True:
            f.append("config-api-model-gap-unnamed")
    if record.get("unchecked_providers"):
        f.append("provider-account-unchecked")
    if record.get("usage_source") not in ("api", "config", "both-reconciled"):
        f.append("usage-source-undeclared")
    if record.get("warning_on_empty") is not True:
        f.append("empty-provider-warning-missing")
    return f


GOOD = {
    "providers": [
        {
            "name": "opencode",
            "models": ["m1"],
            "config_models": ["m1"],
            "gap_named": True,
        },
        {
            "name": "antigravity",
            "models": [],
            "empty_reason": "auth-missing",
            "gap_named": True,
        },
    ],
    "unchecked_providers": [],
    "usage_source": "both-reconciled",
    "warning_on_empty": True,
}


def main():
    findings = validate(GOOD)
    if findings:
        print("FAIL", findings)
        return 1
    print("provider_model_gap_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
