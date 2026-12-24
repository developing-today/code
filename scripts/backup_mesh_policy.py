#!/usr/bin/env python3
"""Backup mesh policy core (#9093).

Pure core: every database is backed up on a 10-15 day cycle,
30-day PITR covers only its window (past it the restic chain is
the protection, and a deleted DB has a 5-day window), delete
protection off is a finding, a failed leg is at-risk never
success, and an unidentified writer is named.
"""
from __future__ import annotations

MIN_CYCLE_DAYS = 10
MAX_CYCLE_DAYS = 15
PITR_DAYS = 30
DELETED_DB_DAYS = 5
LEGS = frozenset({"r2", "laptop", "drive"})


class MeshError(ValueError):
    pass


def _age(value, name="age_days"):
    if value is None:
        return None
    if not isinstance(value, (int, float)) \
            or isinstance(value, bool) or value < 0:
        raise MeshError(f"{name} must be non-negative or None")
    return value


def database_status(name, last_backup_age_days,
                    delete_protection=True):
    if not isinstance(name, str) or not name.strip():
        raise MeshError("database needs a name")
    age = _age(last_backup_age_days)
    findings = []
    if delete_protection is not True:
        findings.append("delete-protection-off")
    if age is None:
        findings.append("never-backed-up")
        state = "never"
    elif age > PITR_DAYS:
        findings.append("past-pitr-window-restic-is-protection")
        state = "overdue"
    elif age > MAX_CYCLE_DAYS:
        state = "overdue"
    elif age >= MIN_CYCLE_DAYS:
        state = "due"
    else:
        state = "fresh"
    return {"name": name, "state": state, "age_days": age,
            "findings": findings}


def deleted_db_status(days_since_delete):
    age = _age(days_since_delete, "days_since_delete")
    if age is None:
        raise MeshError("days_since_delete required")
    return {"resurrectable": age <= DELETED_DB_DAYS,
            "window_days": DELETED_DB_DAYS}


def leg_record(leg, ok, writer=None, verified=False):
    """A failed leg is at-risk, never success; a backup with no
    identified writer or no verification is a named finding."""
    if leg not in LEGS:
        raise MeshError(f"unknown mesh leg {leg!r}")
    findings = []
    if ok is not True:
        findings.append("leg-failed-at-risk")
    if not writer:
        findings.append("writer-unidentified")
    if verified is not True:
        findings.append("unverified-copy")
    return {"leg": leg, "ok": ok is True, "findings": findings,
            "sound": not findings}


def mesh_status(databases, legs):
    """Oldest age includes never-backed-up databases; the mesh is
    sound only with every database fresh/due, no findings, and at
    least two sound legs (one copy is not a mesh)."""
    dbs = [database_status(d["name"], d.get("age_days"),
                           d.get("delete_protection", True))
           for d in databases]
    leg_records = [leg_record(l["leg"], l.get("ok"),
                              l.get("writer"), l.get("verified"))
                   for l in legs]
    never = [d["name"] for d in dbs if d["state"] == "never"]
    ages = [d["age_days"] for d in dbs if d["age_days"] is not None]
    sound_legs = [l for l in leg_records if l["sound"]]
    findings = ([f"{d['name']}:{f}" for d in dbs
                 for f in d["findings"]]
                + [f"{l['leg']}:{f}" for l in leg_records
                   for f in l["findings"]])
    if len(sound_legs) < 2:
        findings.append("fewer-than-two-sound-legs")
    return {"databases": dbs, "legs": leg_records,
            "never_backed_up": never,
            "oldest_age_days": max(ages) if ages else None,
            "findings": findings, "sound": not findings}


def storage_decision(projected_gb, wall_gb, overages_off=True):
    """Overages off means the plan wall is hard: a projection past
    it is refused, not billed."""
    for value, name in ((projected_gb, "projected_gb"),
                        (wall_gb, "wall_gb")):
        if not isinstance(value, (int, float)) \
                or isinstance(value, bool) or value < 0:
            raise MeshError(f"{name} must be non-negative")
    if overages_off and projected_gb > wall_gb:
        return {"fits": False,
                "reason": "past the hard wall with overages off"}
    return {"fits": True, "projected_gb": projected_gb,
            "wall_gb": wall_gb}


def _self_check():
    assert database_status("atlas", 3)["state"] == "fresh"
    assert database_status("atlas", 12)["state"] == "due"
    assert database_status("atlas", None)["state"] == "never"
    assert not deleted_db_status(6)["resurrectable"]
    assert not storage_decision(25, 24)["fits"]
    print("backup_mesh_policy self-check ok")


if __name__ == "__main__":
    _self_check()
