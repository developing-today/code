#!/usr/bin/env python3
"""Four-tier behavioral-divergence severity tags in pre-connect inspection.

Bounded guard slice for developing-today/code#22946 (lane PJ,
2026-12-24). Specialization is capability-predicated (never hardcoded
shell brand names); pre-connect inspection returns the exact four-tier
summary so functional degradation is seen before joining a world.
validate(record) returns named findings; empty means satisfied.
The umbrella stays open for live wiring.
"""

import sys

TIERS = ("cosmetic", "ergonomic", "functional_degraded", "unsupported")
SHELL_BRANDS = {"chrome", "firefox", "safari", "kitty", "wezterm", "electron", "tauri"}


def tier_rank(tier):
    return TIERS.index(tier) if tier in TIERS else -1


def worst_tier(declarations):
    ranks = [tier_rank(d.get("tier")) for d in declarations]
    return TIERS[max(ranks)] if ranks and max(ranks) >= 0 else None


def summarize(declarations):
    counts = {t: 0 for t in TIERS}
    for d in declarations:
        if d.get("tier") in counts:
            counts[d["tier"]] += 1
    return counts


def validate(record):
    f = []
    decls = record.get("declarations") or []
    if not decls:
        f.append("at least one capability-predicated specialization declaration")
    for d in decls:
        if d.get("tier") not in TIERS:
            f.append(
                f"declaration tier must be one of the exact four tiers: {d.get('tier')!r}"
            )
        pred = str(d.get("predicate") or "")
        if not pred.startswith("capability:"):
            f.append(
                "specialization predicated on a capability query, not a brand check"
            )
        if pred.split(":", 1)[-1].strip().lower() in SHELL_BRANDS:
            f.append("never hardcode shell brand names in specialization predicates")
        if not d.get("feature"):
            f.append("every declaration names its feature")
    if record.get("summary_tiers") != list(TIERS):
        f.append("pre-connect summary returns the exact four tiers in order")
    if record.get("summary_counts") != summarize(decls):
        f.append("summary counts match the declarations exactly")
    if record.get("inspection_phase") != "pre-connect":
        f.append(
            "divergence summary is shown in pre-connect inspection, before joining"
        )
    worst = worst_tier(decls)
    if record.get("degraded_warning_shown") is not True:
        f.append("functional_degraded entries warn the user before joining")
    if record.get("unsupported_blocks_join") is not True:
        f.append("unsupported entries block joining unless explicitly acknowledged")
    if not isinstance(record.get("join_blocked"), bool):
        f.append("join_blocked verdict is recorded explicitly")
    if worst in ("cosmetic", "ergonomic") and record.get("join_blocked") is True:
        f.append("cosmetic/ergonomic divergence never blocks joining")
    return f


GOOD = {
    "declarations": [
        {
            "feature": "gpu-canvas",
            "predicate": "capability:webgpu",
            "tier": "functional_degraded",
        },
        {
            "feature": "theme",
            "predicate": "capability:color-scheme",
            "tier": "cosmetic",
        },
    ],
    "summary_tiers": list(TIERS),
    "summary_counts": {
        "cosmetic": 1,
        "ergonomic": 0,
        "functional_degraded": 1,
        "unsupported": 0,
    },
    "inspection_phase": "pre-connect",
    "degraded_warning_shown": True,
    "unsupported_blocks_join": True,
    "join_blocked": False,
}


def _self_check():
    assert validate(GOOD) == [], validate(GOOD)
    for key in GOOD:
        broken = dict(GOOD)
        broken[key] = None
        assert validate(broken), key
    print("divergence_severity_tag_guard: self-check OK")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
