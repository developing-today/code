#!/usr/bin/env python3
"""Guard slice for #28813 (lane PS)."""

GOOD = {
    "attempts": 2,
    "permission_error_retried": False,
    "tag_idempotent": True,
    "digest_bound": True,
    "backoff_seconds": 10,
    "evidence_url": "https://example.invalid/run",
    "partial_published": False,
    "failure_kind": "transient",
}


def validate(r):
    e = []
    if not (lambda v: isinstance(v, int) and 1 <= v <= 3)(r.get("attempts")):
        e.append("attempts_bounded")
    if not (lambda v: v is False)(r.get("permission_error_retried")):
        e.append("permission_not_retried")
    if not (lambda v: v is True)(r.get("tag_idempotent")):
        e.append("tag_idempotent")
    if not (lambda v: v is True)(r.get("digest_bound")):
        e.append("digest_bound")
    if not (lambda v: isinstance(v, (int, float)) and v >= 5)(r.get("backoff_seconds")):
        e.append("backoff_recorded")
    if not (lambda v: isinstance(v, str) and v.startswith("https://"))(
        r.get("evidence_url")
    ):
        e.append("evidence_linked")
    if not (lambda v: v is False)(r.get("partial_published")):
        e.append("partial_not_published")
    if not (lambda v: v in ("none", "permission", "transient", "validation"))(
        r.get("failure_kind")
    ):
        e.append("failure_named")
    return e


def main():
    assert validate(GOOD) == [], validate(GOOD)
    print("OK")


if __name__ == "__main__":
    main()
