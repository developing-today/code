#!/usr/bin/env python3
"""PostgreSQL cumulative-statistics alerting guard (#25377).

Checksum failures, standby recovery conflicts, and dead-tuple /
analyze drift must be surfaced before bloat or silent corruption
escalates. Estimated tuple counters (n_live_tup, n_dead_tup) must
never be treated as exact transactional counters, per-transaction
views (pg_stat_xact_*) must not be labelled cumulative, cumulative
counters must be read with stats_reset awareness, and the exporter
must run as pg_monitor, not superuser.
"""

import sys

ESTIMATED = ("n_live_tup", "n_dead_tup")


def audit(config):
    findings = []
    if not isinstance(config, dict) or not config:
        return ["config: none supplied, cumulative-stats coverage unverified"]
    queries = config.get("queries") or []
    alerts = config.get("alerts") or []
    if not queries:
        findings.append("queries: none supplied, exporter coverage unverified")

    def has_metric(metric):
        return any(a.get("metric") == metric for a in alerts if isinstance(a, dict))

    def has_column(col):
        return any(
            col in (q.get("columns") or []) for q in queries if isinstance(q, dict)
        )

    if not has_column("checksum_failures"):
        findings.append(
            "checksum_failures: not exported from "
            "pg_stat_database, silent corruption invisible"
        )
    elif not has_metric("checksum_failures"):
        findings.append(
            "checksum_failures: exported but no alert; any increase must page"
        )
    for a in alerts:
        if isinstance(a, dict) and a.get("metric") == "checksum_failures":
            t = a.get("threshold")
            if not isinstance(t, (int, float)) or t <= 0:
                findings.append(
                    "checksum_failures: alert threshold must "
                    "be > 0 (first failure pages)"
                )
    if config.get("standby"):
        if not has_column("confl_lock") and not any(
            q.get("source") == "pg_stat_database_conflicts"
            for q in queries
            if isinstance(q, dict)
        ):
            findings.append(
                "standby: pg_stat_database_conflicts not "
                "exported, recovery conflicts invisible"
            )
        elif not has_metric("standby_conflicts"):
            findings.append(
                "standby: conflicts exported but no standby_conflicts alert"
            )
    if not (
        has_metric("dead_tuple_ratio")
        or has_metric("n_dead_tup")
        or has_metric("n_mod_since_analyze")
    ):
        findings.append(
            "bloat: no dead-tuple / n_mod_since_analyze drift "
            "alert before bloat escalates"
        )
    for q in queries:
        if not isinstance(q, dict):
            findings.append("query: not a mapping")
            continue
        name = q.get("name") or "query"
        src = q.get("source") or ""
        if src.startswith("pg_stat_xact") and q.get("cumulative"):
            findings.append(f"{name}: {src} is per-transaction, labelled cumulative")
        if (
            src.startswith("pg_stat")
            and not src.startswith("pg_stat_xact")
            and not q.get("tracks_stats_reset")
        ):
            findings.append(
                f"{name}: cumulative source {src} read without "
                "stats_reset awareness (reset looks like a drop)"
            )
    for a in alerts:
        if not isinstance(a, dict):
            findings.append("alert: not a mapping")
            continue
        if a.get("metric") in ESTIMATED and a.get("exact"):
            findings.append(
                f"{a.get('name') or a['metric']}: {a['metric']} "
                "is an estimate, alert treats it as exact"
            )
    role = config.get("exporter_role") or {}
    if role.get("superuser"):
        findings.append("exporter_role: superuser; use pg_monitor")
    elif queries and not role.get("pg_monitor"):
        findings.append(
            "exporter_role: pg_monitor not granted, stats views may be silently empty"
        )
    return findings


def _self_check():
    good = {
        "standby": True,
        "exporter_role": {"pg_monitor": True},
        "queries": [
            {
                "name": "db",
                "source": "pg_stat_database",
                "columns": ["checksum_failures"],
                "tracks_stats_reset": True,
            },
            {
                "name": "conf",
                "source": "pg_stat_database_conflicts",
                "columns": ["confl_lock"],
                "tracks_stats_reset": True,
            },
            {
                "name": "tbl",
                "source": "pg_stat_user_tables",
                "columns": ["n_dead_tup", "n_mod_since_analyze"],
                "tracks_stats_reset": True,
            },
        ],
        "alerts": [
            {"name": "ck", "metric": "checksum_failures", "threshold": 1},
            {"name": "sc", "metric": "standby_conflicts", "threshold": 1},
            {"name": "bloat", "metric": "dead_tuple_ratio", "threshold": 0.2},
        ],
    }
    assert audit(good) == [], audit(good)
    bad = dict(good, alerts=[])
    assert any("no alert" in f for f in audit(bad)), audit(bad)
    print("pg_cumulative_stats_guard self-check ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
