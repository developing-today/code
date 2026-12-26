#!/usr/bin/env python3
"""Graph-query / live-subscription / linked-list journal SDK core (#21986).

Pure pieces: hash-linked journal append+verify (tamper-evident),
subscription filter matching over change events, bounded query-plan
validation, and schema-to-Roc type naming. Roc SDK wiring stays open.
"""

from __future__ import annotations

import hashlib
import json
import re
import sys

MAX_DEPTH = 8
MAX_LIMIT = 1000


def journal_append(entries: list[dict], payload: dict) -> dict:
    prev = entries[-1]["hash"] if entries else "0" * 64
    body = json.dumps({"prev": prev, "payload": payload}, sort_keys=True)
    entry = {
        "seq": len(entries),
        "prev": prev,
        "payload": payload,
        "hash": hashlib.sha256(body.encode()).hexdigest(),
    }
    entries.append(entry)
    return entry


def journal_verify(entries: list[dict]) -> dict:
    prev = "0" * 64
    for i, e in enumerate(entries):
        body = json.dumps({"prev": e["prev"], "payload": e["payload"]}, sort_keys=True)
        if (
            e["seq"] != i
            or e["prev"] != prev
            or e["hash"] != hashlib.sha256(body.encode()).hexdigest()
        ):
            return {"ok": False, "broken_at": i}
        prev = e["hash"]
    return {"ok": True, "entries": len(entries)}


def subscription_matches(sub: dict, event: dict) -> bool:
    """A live subscription fires only on its entity kind, watched fields,
    and (when set) matching label; deletes always fire for watched kinds
    so subscribers can evict."""
    if event.get("kind") != sub.get("kind"):
        return False
    if sub.get("label") and event.get("label") != sub["label"]:
        return False
    if event.get("op") == "delete":
        return True
    fields = sub.get("fields")
    if fields:
        changed = set(event.get("changed", []))
        return bool(changed & set(fields))
    return True


def validate_plan(plan: dict) -> list[str]:
    errors = []
    depth = plan.get("depth", 1)
    if not isinstance(depth, int) or not 1 <= depth <= MAX_DEPTH:
        errors.append(f"depth must be 1..{MAX_DEPTH}")
    limit = plan.get("limit", 100)
    if not isinstance(limit, int) or not 1 <= limit <= MAX_LIMIT:
        errors.append(f"limit must be 1..{MAX_LIMIT} (unbounded scans refused)")
    if not plan.get("root_kind"):
        errors.append("root_kind required")
    return errors


def roc_type_name(schema_name: str) -> str:
    parts = re.split(r"[^A-Za-z0-9]+", schema_name)
    name = "".join(p[:1].upper() + p[1:] for p in parts if p)
    if not name or name[0].isdigit():
        raise ValueError(f"cannot derive Roc type name from {schema_name!r}")
    return name


def self_check() -> dict:
    j: list[dict] = []
    journal_append(j, {"op": "put", "id": 1})
    journal_append(j, {"op": "put", "id": 2})
    assert journal_verify(j)["ok"]
    assert roc_type_name("user-profile") == "UserProfile"
    return {"ok": True}


if __name__ == "__main__":
    print(json.dumps(self_check()))
    sys.exit(0)
