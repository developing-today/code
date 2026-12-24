#!/usr/bin/env python3
"""Flecs relationship indexing / fragmentation policy (#24348).

Pure core separating three representations of the same membership
relation -- default pairs (one table per group), a group field plus a
maintained reverse index, and a nonfragmenting relationship (one
table) -- behind one sorted-map oracle, so a benchmark can vary
group cardinality and churn without the representation deciding
which relationships a reader may see.  Also validates a benchmark
plan: per-call vs held query, explicit cache modes, totals inclusive
of cache creation/invalidation/iteration/destruction, unsupported
combinations reported, and no recommendation without both update
and query costs.
"""
from __future__ import annotations

STRATEGIES = ("pairs", "field_reverse", "nonfragmenting")
CACHE_MODES = ("none", "auto", "all")
COST_PHASES = ("cache_create", "invalidate", "iterate", "destroy",
               "update", "query")


class RelationshipError(ValueError):
    pass


class RelationshipIndex:
    def __init__(self, strategy):
        if strategy not in STRATEGIES:
            raise RelationshipError(f"unknown strategy {strategy!r}")
        self.strategy = strategy
        self._gen = {}          # entity -> live generation
        self._retired = set()   # (entity, generation)
        self._group = {}        # entity -> group
        self._reverse = {}      # group -> set(entity); field_reverse
        self._seen_groups = set()

    def spawn(self, entity, generation):
        if (entity, generation) in self._retired:
            raise RelationshipError("retired generation cannot respawn")
        if entity in self._gen:
            raise RelationshipError("entity already live")
        self._gen[entity] = generation

    def _check(self, entity, generation):
        if self._gen.get(entity) != generation:
            raise RelationshipError("stale or retired generation")

    def assign(self, entity, generation, group):
        self._check(entity, generation)
        old = self._group.get(entity)
        if old == group:
            return False  # repeated assignment is idempotent
        if old is not None and self.strategy == "field_reverse":
            self._reverse[old].discard(entity)
        self._group[entity] = group
        self._seen_groups.add(group)
        if self.strategy == "field_reverse":
            self._reverse.setdefault(group, set()).add(entity)
        return True

    def unassign(self, entity, generation):
        self._check(entity, generation)
        old = self._group.pop(entity, None)
        if old is not None and self.strategy == "field_reverse":
            self._reverse[old].discard(entity)
        return old is not None

    def despawn(self, entity, generation):
        self._check(entity, generation)
        self.unassign(entity, generation)
        del self._gen[entity]
        self._retired.add((entity, generation))

    def query(self, group):
        """Sorted (entity, generation) members; empty group is []."""
        if self.strategy == "field_reverse":
            members = self._reverse.get(group, ())
        else:
            members = [e for e, g in self._group.items() if g == group]
        return sorted((e, self._gen[e]) for e in members)

    def oracle(self):
        """Sorted-map view every strategy must agree on."""
        return {g: self.query(g) for g in sorted(self._seen_groups)}

    def stats(self):
        live_groups = {g for g in self._group.values()}
        tables = len(live_groups) if self.strategy == "pairs" else 1
        return {"strategy": self.strategy, "tables": tables,
                "index_entries": len(self._group),
                "live_groups": len(live_groups),
                "empty_groups": len(self._seen_groups - live_groups),
                "entities": len(self._gen)}


def check_benchmark_plan(plan):
    """Findings for a #24348 measurement plan; [] means sound."""
    findings = []
    if set(plan.get("query_lifetimes", ())) != {"per_call", "held"}:
        findings.append("compare query built per call and held")
    modes = plan.get("cache_modes", {})
    for mode in CACHE_MODES:
        if mode not in modes:
            findings.append(f"cache mode {mode} unreported")
        elif modes[mode] not in ("measured", "unsupported"):
            findings.append(f"cache mode {mode} must be measured or "
                            "explicitly unsupported")
    missing = [p for p in COST_PHASES if p not in plan.get("costs", ())]
    if missing:
        findings.append(f"totals must include {missing}")
    if not plan.get("fixed_tape"):
        findings.append("entity count, tag density and tape fixed")
    if plan.get("vary") != ["group_cardinality", "churn", "despawn"]:
        findings.append("vary cardinality, churn and despawn separately")
    if set(plan.get("strategies", ())) != set(STRATEGIES):
        findings.append("compare all three representations")
    if not plan.get("oracle_outside_timing"):
        findings.append("sorted-map checks outside timing")
    if plan.get("recommendation") and not (
            {"update", "query"} <= set(plan.get("costs", ()))):
        findings.append("no recommendation without update+query costs")
    return findings


def _self_check():
    idx = RelationshipIndex("field_reverse")
    idx.spawn("a", 1); idx.assign("a", 1, "room1")
    assert idx.query("room1") == [("a", 1)]
    assert check_benchmark_plan({})  # incomplete plan is flagged
    print("flecs_relationship_index self-check ok")


if __name__ == "__main__":
    _self_check()
