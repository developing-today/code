#!/usr/bin/env python3
"""Guard for developing-today/code#3142: pm stack -> Supabase migration.

Direction: state lives in Supabase in domain-appropriate schemas;
components read/write the database; local files become caches or
exports, never the only copy. Existing contracts are preserved while
each phase moves.
"""


def evaluate(plan):
    findings = []
    stores = plan.get("stores") or []
    for store in stores:
        name = store.get("name", "?")
        if store.get("only_copy_is_local_file"):
            findings.append(
                "%s: local file must never be the only copy of state" % name
            )
        if store.get("migrated") and not store.get("schema"):
            findings.append("%s: migrated store needs a domain schema" % name)
        if store.get("migrated") and store.get("local_role") not in (
            "cache",
            "export",
            "view",
            None,
        ):
            findings.append(
                "%s: after migration the local file is cache/export/view only" % name
            )
    if not plan.get("orchestration_json_generated_export"):
        findings.append("orchestration.json must become a generated export")
    if not plan.get("dashboard_contract_preserved"):
        findings.append("dashboard contract shape must be preserved across the move")
    if not plan.get("aggregator_semantics_preserved"):
        findings.append("aggregator apply/result semantics must be preserved")
    if not plan.get("feed_db_first"):
        findings.append("fleet-feed snapshots land as DB rows first; JSON is derived")
    if plan.get("feed_json_transported_as_source"):
        findings.append("served feed JSON is derived, not transported as the source")
    if not plan.get("backlog_markdown_is_view"):
        findings.append("backlog markdown becomes a view over DB + GitHub state")
    return findings


GOOD_PLAN = {
    "stores": [
        {
            "name": "orchestration-state",
            "migrated": True,
            "schema": "automation",
            "local_role": "export",
            "only_copy_is_local_file": False,
        },
        {
            "name": "aggregator-actions",
            "migrated": True,
            "schema": "pm",
            "local_role": "cache",
            "only_copy_is_local_file": False,
        },
    ],
    "orchestration_json_generated_export": True,
    "dashboard_contract_preserved": True,
    "aggregator_semantics_preserved": True,
    "feed_db_first": True,
    "feed_json_transported_as_source": False,
    "backlog_markdown_is_view": True,
}


def main():
    findings = evaluate(GOOD_PLAN)
    assert not findings, findings
    print("pm_supabase_migration_guard self-check PASS")


if __name__ == "__main__":
    main()
