#!/usr/bin/env python3
"""Migration, performance, rollback, hosted conformance guard (#9462, HYD-09).

Cursor/artifact migration is versioned and reversible, rollback is
rehearsed before it is needed, hosted and local contracts agree, and a
performance budget bounds the hydrated path. Names: migration
unversioned, rollback unrehearsed, rollback loses data, hosted parity
unverified, perf budget missing, perf over budget unflagged, cursor
downgrade unhandled, migration claimed without evidence.
"""


def evaluate(snap):
    f = []
    if snap.get("migrated") and not snap.get("migration_version"):
        f.append("migration-unversioned")
    if snap.get("migrated") and not snap.get("rollback_rehearsed"):
        f.append("rollback-unrehearsed")
    if snap.get("rolled_back") and not snap.get("rollback_preserves_data"):
        f.append("rollback-loses-data")
    if snap.get("hosted") and not snap.get("hosted_parity_verified"):
        f.append("hosted-parity-unverified")
    if not snap.get("perf_budget_ms"):
        f.append("perf-budget-missing")
    if (
        snap.get("perf_budget_ms")
        and snap.get("perf_observed_ms") is not None
        and snap["perf_observed_ms"] > snap["perf_budget_ms"]
        and not snap.get("over_budget_flagged")
    ):
        f.append("perf-over-budget-unflagged")
    if snap.get("cursor_downgraded") and not snap.get("downgrade_handled"):
        f.append("cursor-downgrade-unhandled")
    if snap.get("migration_claimed_done") and not snap.get("migration_evidence"):
        f.append("migration-without-evidence")
    return f


def _self_check():
    ok = {
        "migrated": True,
        "migration_version": "v3",
        "rollback_rehearsed": True,
        "rolled_back": True,
        "rollback_preserves_data": True,
        "hosted": True,
        "hosted_parity_verified": True,
        "perf_budget_ms": 2000,
        "perf_observed_ms": 900,
        "over_budget_flagged": False,
        "cursor_downgraded": True,
        "downgrade_handled": True,
        "migration_claimed_done": True,
        "migration_evidence": "run-1",
    }
    assert evaluate(ok) == []
    assert "rollback-unrehearsed" in evaluate(dict(ok, rollback_rehearsed=False))
    print("hydration_migration_rollback_guard self-check OK")


if __name__ == "__main__":
    _self_check()
