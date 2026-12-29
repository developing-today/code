#!/usr/bin/env python3
"""Central management surface guard (#5008, pm stack phase 5).

One place to inspect, pause, and repair every pm-stack component
(aggregator, fleet feed, dashboard, orchestration, dispatch, usage
hub) over migrated state, with the schema map matching the live
tables. Pause/repair respect the existing single-writer rules, and
the surface starts only after phases 1-4 close and the P0/P1
migration preconditions are verified.
"""

COMPONENTS = {
    "aggregator",
    "fleet-feed",
    "dashboard",
    "orchestration",
    "dispatch",
    "usage-hub",
}
ACTIONS = {"inspect", "pause", "repair"}


def evaluate(snap):
    f = []
    if set(snap.get("components_covered") or []) != COMPONENTS:
        f.append("component-coverage-incomplete")
    if set(snap.get("actions") or []) != ACTIONS:
        f.append("action-set-incomplete")
    if not snap.get("single_surface"):
        f.append("not-one-surface")
    if not snap.get("schema_map_matches_live"):
        f.append("schema-map-drifted-from-live")
    if not snap.get("single_writer_respected"):
        f.append("single-writer-violated")
    if not snap.get("repair_actions_documented"):
        f.append("repair-actions-undocumented")
    if snap.get("started"):
        if not snap.get("phases_1_to_4_closed"):
            f.append("started-before-phases-1-to-4-closed")
        if not snap.get("p0_backup_legs_verified"):
            f.append("started-without-p0-backup-legs")
        if not snap.get("p1_schema_vetted"):
            f.append("started-without-p1-schema-vetted")
    if snap.get("pause_bypasses_writer"):
        f.append("pause-bypasses-single-writer")
    return f


def _self_check():
    ok = {
        "components_covered": sorted(COMPONENTS),
        "actions": sorted(ACTIONS),
        "single_surface": True,
        "schema_map_matches_live": True,
        "single_writer_respected": True,
        "repair_actions_documented": True,
        "started": True,
        "phases_1_to_4_closed": True,
        "p0_backup_legs_verified": True,
        "p1_schema_vetted": True,
        "pause_bypasses_writer": False,
    }
    assert evaluate(ok) == []
    assert "started-before-phases-1-to-4-closed" in evaluate(
        dict(ok, phases_1_to_4_closed=False)
    )
    print("pm_management_surface_guard self-check OK")


if __name__ == "__main__":
    _self_check()
