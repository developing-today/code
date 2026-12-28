#!/usr/bin/env python3
"""Guard slice for #26732 (lane PS)."""

GOOD = {
    "sequence": 2,
    "previous_url": "https://github.com/x/y/issues/1",
    "rows_dropped": 0,
    "comment_chars": 50000,
    "prev_hash": "abcdef123456",
    "continuation_of": 26732,
    "verdict_count": 10,
    "duplicate_rows": 0,
}


def validate(r):
    e = []
    if not (lambda v: isinstance(v, int) and v >= 1)(r.get("sequence")):
        e.append("sequence_monotonic")
    if not (lambda v: isinstance(v, str) and "github.com" in v)(r.get("previous_url")):
        e.append("backlink_present")
    if not (lambda v: v == 0)(r.get("rows_dropped")):
        e.append("rows_accounted")
    if not (lambda v: isinstance(v, int) and v <= 60000)(r.get("comment_chars")):
        e.append("ceiling_respected")
    if not (lambda v: isinstance(v, str) and len(v) >= 12)(r.get("prev_hash")):
        e.append("hash_chained")
    if not (lambda v: isinstance(v, int) and v > 0)(r.get("continuation_of")):
        e.append("continuation_named")
    if not (lambda v: isinstance(v, int) and v > 0)(r.get("verdict_count")):
        e.append("verdicts_present")
    if not (lambda v: v == 0)(r.get("duplicate_rows")):
        e.append("no_duplicate_rows")
    return e


def main():
    assert validate(GOOD) == [], validate(GOOD)
    print("OK")


if __name__ == "__main__":
    main()
