#!/usr/bin/env python3
"""Atlas ingestion program guard (#6018).

Semi-automated ingestion updates with delta-only refresh, a
provenance model extending #3125 (source-system marks, version
lineage, repo@commit:path pinning), secret material only in the
secret DBs, classification revalidation, a usefulness filter,
disk/IO monitoring, plan spend at or under the ceiling, and every
statement/child tracked with a disposition on the programme issue.
"""


def evaluate(snap):
    f = []
    if not snap.get("delta_only_updates"):
        f.append("full-reingest-not-delta")
    if not snap.get("provenance_extends_3125"):
        f.append("provenance-not-extending-3125")
    if not snap.get("source_marks_and_lineage"):
        f.append("source-marks-or-lineage-missing")
    if snap.get("secret_outside_secret_dbs"):
        f.append("secret-material-outside-secret-dbs")
    if not snap.get("classification_revalidated"):
        f.append("classification-not-revalidated")
    if not snap.get("usefulness_filter"):
        f.append("no-usefulness-filter")
    if not snap.get("disk_io_monitored"):
        f.append("disk-io-unmonitored")
    spend, ceiling = snap.get("plan_spend_usd"), snap.get("plan_ceiling_usd")
    if spend is None or ceiling is None or spend > ceiling:
        f.append("plan-spend-over-ceiling")
    if not snap.get("statements_have_dispositions"):
        f.append("statement-dispositions-missing")
    if not snap.get("children_linked_to_tracker"):
        f.append("children-not-linked-to-tracker")
    if snap.get("new_db_not_turso"):
        f.append("new-database-not-turso")
    return f


def _self_check():
    ok = {
        "delta_only_updates": True,
        "provenance_extends_3125": True,
        "source_marks_and_lineage": True,
        "secret_outside_secret_dbs": False,
        "classification_revalidated": True,
        "usefulness_filter": True,
        "disk_io_monitored": True,
        "plan_spend_usd": 24.92,
        "plan_ceiling_usd": 24.92,
        "statements_have_dispositions": True,
        "children_linked_to_tracker": True,
        "new_db_not_turso": False,
    }
    assert evaluate(ok) == []
    assert "secret-material-outside-secret-dbs" in evaluate(
        dict(ok, secret_outside_secret_dbs=True)
    )
    print("atlas_ingestion_program_guard self-check OK")


if __name__ == "__main__":
    _self_check()
