#!/usr/bin/env python3
"""Fleet-feed DB-first guard (#5006, pm stack -> Supabase phase 3).

Fleet-feed snapshots land as Supabase rows first; the JSON the
aggregator serves is derived from the DB, not transported
file-to-file. Served JSON shape does not change. The file pipeline
keeps working until the DB path is verified, then the flip is
reversible (no big-bang). Preconditions P0 (pmp_links backup legs)
and P1 (target schema vetted) are verified before the flip, and
removing the transported JSON files must not change the dashboard.
This guard names each violation of that contract.
"""


def evaluate(snap):
    f = []
    if snap.get("snapshot_landing") != "db-rows-first":
        f.append("snapshot-not-db-first")
    if snap.get("served_json_source") != "derived-from-db":
        f.append("served-json-not-derived")
    if snap.get("served_shape_changed"):
        f.append("served-shape-changed")
    if snap.get("flipped"):
        if not snap.get("p0_backup_legs_verified"):
            f.append("flip-without-p0-backup-legs")
        if not snap.get("p1_schema_vetted"):
            f.append("flip-without-p1-schema-vetted")
        if not snap.get("db_path_verified"):
            f.append("flip-before-db-path-verified")
        if not snap.get("flip_reversible"):
            f.append("flip-not-reversible")
    if snap.get("file_pipeline_retired") and not snap.get("db_path_verified"):
        f.append("file-pipeline-retired-early")
    if snap.get("dashboard_changed_without_files"):
        f.append("dashboard-depends-on-transported-files")
    return f


def _self_check():
    ok = {
        "snapshot_landing": "db-rows-first",
        "served_json_source": "derived-from-db",
        "served_shape_changed": False,
        "flipped": True,
        "p0_backup_legs_verified": True,
        "p1_schema_vetted": True,
        "db_path_verified": True,
        "flip_reversible": True,
        "file_pipeline_retired": True,
        "dashboard_changed_without_files": False,
    }
    assert evaluate(ok) == []
    assert "flip-without-p0-backup-legs" in evaluate(
        dict(ok, p0_backup_legs_verified=False)
    )
    print("pm_fleet_feed_db_first_guard self-check OK")


if __name__ == "__main__":
    _self_check()
