#!/usr/bin/env python3
"""Audit continuation-ledger seal integrity guard (#26732, lane NW slice).

Pure record validator: validate(record) returns named findings; empty = pass.
Umbrella stays open for live wiring.
"""

import sys


def validate(record):
    f = []
    if not isinstance(record, dict):
        return ["record-not-object"]
    entries = record.get("entries")
    if not isinstance(entries, list) or not entries:
        return ["no-entries-recorded"]
    prev = None
    seen = set()
    for e in entries:
        if not isinstance(e, dict):
            f.append("entry-not-object")
            continue
        seq = e.get("seq")
        if seq in seen:
            f.append("duplicate-seq")
        seen.add(seq)
        if prev is not None and isinstance(seq, int) and seq != prev + 1:
            f.append("seq-gap")
        if isinstance(seq, int):
            prev = seq
        if not e.get("digest"):
            f.append("entry-digest-missing")
        if prev is not None and e.get("prev_digest") is None and seq not in (0, 1):
            f.append("prev-digest-missing")
        if e.get("verdict") not in ("complete", "incomplete", "blocked"):
            f.append("verdict-unknown")
    if record.get("sealed") and not record.get("seal_digest"):
        f.append("sealed-without-digest")
    if record.get("sealed") and record.get("entries_after_seal"):
        f.append("entries-after-seal")
    if record.get("ceiling_reached") and not record.get("continuation_linked"):
        f.append("ceiling-without-continuation")
    return f


GOOD = {
    "entries": [
        {"seq": 1, "digest": "d1", "verdict": "complete"},
        {"seq": 2, "digest": "d2", "prev_digest": "d1", "verdict": "blocked"},
    ],
    "sealed": True,
    "seal_digest": "s",
}


def main():
    findings = validate(GOOD)
    if findings:
        print("FAIL", findings)
        return 1
    print("audit_ledger_seal_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
