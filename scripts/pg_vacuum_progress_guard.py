#!/usr/bin/env python3
"""PostgreSQL vacuum progress saturation guard (#25647).

pg_stat_progress_vacuum exposes index_vacuum_count (how many index
vacuum passes a single VACUUM needed) and, on PostgreSQL 16+,
dead_tuple_bytes vs max_dead_tuple_bytes (how full the dead-tuple
store bounded by maintenance_work_mem is).  Repeated index passes
mean the store keeps filling and spilling to another pass -- the
classic undersized-maintenance_work_mem signal -- and a truncating
heap phase waiting on a lock is a stall, not progress.  This guard
evaluates progress rows (joined with pg_stat_activity /
pg_stat_progress_create_index on pid) and lints runbooks for the
diagnostic.
"""

from __future__ import annotations

DIAGNOSTIC_SQL = """
SELECT v.pid, v.datname, v.relname, v.phase, v.index_vacuum_count,
       v.dead_tuple_bytes, v.max_dead_tuple_bytes,
       a.wait_event_type, a.wait_event, a.state,
       ci.phase AS create_index_phase
FROM pg_stat_progress_vacuum AS v
LEFT JOIN pg_stat_activity AS a ON a.pid = v.pid
LEFT JOIN pg_stat_progress_create_index AS ci ON ci.pid = v.pid
""".strip()

_RUNBOOK_TOKENS = (
    "pg_stat_progress_vacuum",
    "index_vacuum_count",
    "dead_tuple_bytes",
    "max_dead_tuple_bytes",
    "pg_stat_progress_create_index",
    "pg_stat_activity",
)

TRUNCATING_PHASE = "truncating heap"


class GuardError(ValueError):
    pass


def _int_field(row, name, *, required=True):
    value = row.get(name)
    if value is None:
        if required:
            raise GuardError(f"progress row missing {name!r}: {row!r}")
        return None
    if isinstance(value, bool) or not isinstance(value, int):
        raise GuardError(f"{name} must be an int, got {value!r}")
    if value < 0:
        raise GuardError(f"{name} must be >= 0, got {value}")
    return value


def evaluate_row(row, *, activity_pids=None) -> list[str]:
    """Findings for one joined pg_stat_progress_vacuum row."""
    if not isinstance(row, dict):
        raise GuardError(f"progress row must be a dict, got {row!r}")
    pid = _int_field(row, "pid")
    if pid == 0:
        raise GuardError("pid must be positive")
    passes = _int_field(row, "index_vacuum_count")
    dead = _int_field(row, "dead_tuple_bytes", required=False)
    dead_max = _int_field(row, "max_dead_tuple_bytes", required=False)
    findings = []
    if activity_pids is not None and pid not in activity_pids:
        findings.append(
            f"pid {pid}: vacuum progress row has no pg_stat_activity "
            "join partner; snapshot is stale or the backend exited"
        )
    if passes >= 2:
        findings.append(
            f"pid {pid}: index_vacuum_count={passes} repeated index "
            "vacuum passes; dead-tuple store (maintenance_work_mem) "
            "is undersized for this relation"
        )
    if dead is not None and dead_max is not None:
        if dead_max == 0:
            findings.append(
                f"pid {pid}: max_dead_tuple_bytes=0; saturation "
                "cannot be judged, check server version/settings"
            )
        elif dead >= dead_max:
            findings.append(
                f"pid {pid}: dead_tuple_bytes={dead} saturated at "
                f"max_dead_tuple_bytes={dead_max}; another index "
                "vacuum pass is forced"
            )
        elif dead * 10 >= dead_max * 9:
            findings.append(
                f"pid {pid}: dead_tuple_bytes={dead} at >=90% of "
                f"max_dead_tuple_bytes={dead_max}; near saturation"
            )
    phase = row.get("phase")
    if phase == TRUNCATING_PHASE:
        wait_type = row.get("wait_event_type")
        wait = row.get("wait_event")
        if wait_type == "Lock" or (isinstance(wait, str) and "lock" in wait.lower()):
            findings.append(
                f"pid {pid}: truncating heap phase stalled on a lock "
                f"(wait_event={wait!r}); ACCESS EXCLUSIVE lock is "
                "queued behind / ahead of other sessions"
            )
    return findings


def evaluate_snapshot(rows, *, activity_pids=None) -> list[str]:
    """Findings for a whole snapshot; duplicate pids are a defect in
    the join (one backend runs one vacuum), never silently merged."""
    findings = []
    seen = set()
    for row in rows:
        pid = row.get("pid") if isinstance(row, dict) else None
        if pid in seen:
            findings.append(
                f"pid {pid}: duplicate vacuum progress rows; the pid join fanned out"
            )
            continue
        seen.add(pid)
        findings.extend(evaluate_row(row, activity_pids=activity_pids))
    return findings


def lint_runbook(text: str) -> list[str]:
    """A runbook covering vacuum stalls must name the progress view,
    both saturation columns, and the pid join partners."""
    return [
        f"runbook missing {token!r}; the vacuum saturation diagnostic is incomplete"
        for token in _RUNBOOK_TOKENS
        if token not in text
    ]


def _self_check() -> None:
    healthy = {
        "pid": 10,
        "phase": "vacuuming heap",
        "index_vacuum_count": 1,
        "dead_tuple_bytes": 100,
        "max_dead_tuple_bytes": 1000,
    }
    assert evaluate_row(healthy, activity_pids={10}) == []
    bad = dict(healthy, index_vacuum_count=3, dead_tuple_bytes=1000)
    assert len(evaluate_row(bad)) == 2
    stall = dict(
        healthy, phase=TRUNCATING_PHASE, wait_event_type="Lock", wait_event="relation"
    )
    assert len(evaluate_row(stall)) == 1
    assert lint_runbook(DIAGNOSTIC_SQL) == []
    assert len(lint_runbook("check pg_stat_progress_vacuum")) == 5
    print("pg_vacuum_progress_guard self-check ok")


if __name__ == "__main__":
    _self_check()
