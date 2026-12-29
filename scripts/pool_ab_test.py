#!/usr/bin/env python3
"""Controlled pool A/B test core (#1342).

Pool changes do not land on vibes: a candidate configuration runs a
small batch of comparable real tasks against the incumbent, and the
verdict comes from measured per-arm numbers. This is the pure core:
batch comparability validation (same kind/effort class per arm, at
least 3 tasks per arm for a directional read, 6 for a config-change
recommendation), per-arm aggregation (completion, wall-clock,
tokens, stalls, 48h rework), and a verdict that refuses to recommend
on thin or incomparable batches instead of laundering noise into a
decision.
"""

import statistics

MIN_DIRECTIONAL = 3
MIN_RECOMMEND = 6


def validate_batch(tasks):
    """tasks: [{arm, kind, effort}]. Returns problems list (empty=ok)."""
    problems = []
    arms = {}
    for t in tasks:
        arms.setdefault(t["arm"], []).append(t)
    if len(arms) != 2:
        problems.append(f"need exactly 2 arms, got {len(arms)}")
    for arm, items in sorted(arms.items()):
        if len(items) < MIN_DIRECTIONAL:
            problems.append(
                f"arm {arm}: {len(items)} tasks < {MIN_DIRECTIONAL} minimum"
            )
        classes = {(t["kind"], t["effort"]) for t in items}
        if len(classes) > 1:
            problems.append(f"arm {arm}: mixed kind/effort {sorted(classes)}")
    class_sets = [{(t["kind"], t["effort"]) for t in items} for items in arms.values()]
    if len(class_sets) == 2 and class_sets[0] != class_sets[1]:
        problems.append("arms are not comparable: kind/effort differs")
    return problems


def aggregate_arm(results):
    """results: [{completed, wall_s, tokens, stalls, rework_48h}]."""
    n = len(results)
    if n == 0:
        return {"n": 0, "completion_rate": None}
    done = [r for r in results if r["completed"]]
    return {
        "n": n,
        "completion_rate": len(done) / n,
        "median_wall_s": (
            statistics.median(r["wall_s"] for r in done) if done else None
        ),
        "median_tokens": (
            statistics.median(r["tokens"] for r in done) if done else None
        ),
        "stalls_per_task": sum(r["stalls"] for r in results) / n,
        "rework_rate": sum(1 for r in results if r["rework_48h"]) / n,
    }


def verdict(candidate, incumbent):
    """candidate/incumbent: aggregate_arm dicts. Never recommends thin."""
    if candidate["n"] < MIN_DIRECTIONAL or incumbent["n"] < MIN_DIRECTIONAL:
        return {
            "verdict": "insufficient",
            "reason": "below directional minimum per arm",
        }
    recommendable = candidate["n"] >= MIN_RECOMMEND and incumbent["n"] >= MIN_RECOMMEND
    wins = 0
    losses = 0
    if candidate["completion_rate"] > incumbent["completion_rate"]:
        wins += 1
    elif candidate["completion_rate"] < incumbent["completion_rate"]:
        losses += 1
    for key in ("median_wall_s", "median_tokens", "stalls_per_task", "rework_rate"):
        c, i = candidate[key], incumbent[key]
        if c is None or i is None or c == i:
            continue
        if c < i:
            wins += 1
        else:
            losses += 1
    if wins > losses:
        return {
            "verdict": "candidate" if recommendable else "lean-candidate",
            "wins": wins,
            "losses": losses,
            "recommend": recommendable,
        }
    if losses > wins:
        return {
            "verdict": "incumbent" if recommendable else "lean-incumbent",
            "wins": wins,
            "losses": losses,
            "recommend": recommendable,
        }
    return {
        "verdict": "inconclusive",
        "wins": wins,
        "losses": losses,
        "recommend": False,
    }
