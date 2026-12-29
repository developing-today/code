#!/usr/bin/env python3
"""#9465 checkpoint/handoff snapshots — freshness angle (lane MO, 2026-12-24)."""


def validate(r):
    f = []
    if not r.get("snapshot_id"):
        f.append("missing snapshot id")
    if r.get("schema_version") is None:
        f.append("missing schema version")
    if r.get("age_s") is None or r["age_s"] > r.get("freshness_bound_s", 86400):
        f.append("snapshot stale or age unknown")
    if not r.get("content_hash"):
        f.append("missing content hash")
    if r.get("hash_mismatch"):
        f.append("content hash mismatch refused")
    for section in ("state", "next_steps", "open_questions"):
        if section not in (r.get("sections") or []):
            f.append("missing section: " + section)
    if r.get("secrets_included"):
        f.append("secrets must not ride in a handoff snapshot")
    if r.get("supersedes") and r.get("supersedes") == r.get("snapshot_id"):
        f.append("snapshot cannot supersede itself")
    if not r.get("author"):
        f.append("missing snapshot author")
    return f


GOOD = dict(
    snapshot_id="snap-1",
    schema_version=1,
    age_s=600,
    freshness_bound_s=86400,
    content_hash="abc",
    sections=["state", "next_steps", "open_questions"],
    author="felix",
)


def main():
    assert validate(dict(GOOD)) == [], validate(dict(GOOD))
    print("SELF-CHECK-PASS")


if __name__ == "__main__":
    main()
