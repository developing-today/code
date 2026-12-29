#!/usr/bin/env python3
"""Two-agreeing-reads gate for steward queue-health figures (#4921).

Queue-health figures were repeatedly recorded from a single tool
delivery that later proved fabricated/truncated/carried-over. The
rule: a figure may be recorded only when two independent on-disk
reads agree exactly on every queue count. This helper compares two
snapshot dicts ({queue: {state: count}}); disagreement, a missing
queue/state, or a non-integer count refuses recording and names
every differing cell. Agreement yields the canonical ledger line.
"""


def _cells(snapshot):
    if not isinstance(snapshot, dict) or not snapshot:
        raise ValueError("snapshot must be a non-empty {queue: {state: count}} object")
    cells = {}
    for queue, states in snapshot.items():
        if not isinstance(states, dict) or not states:
            raise ValueError(f"queue {queue!r} must map state -> count")
        for state, count in states.items():
            if not isinstance(count, int) or isinstance(count, bool) or count < 0:
                raise ValueError(
                    f"count for {queue}/{state} must be a non-negative int"
                )
            cells[(queue, state)] = count
    return cells


def compare_reads(first, second):
    """Return sorted list of disagreement strings ([] = agree)."""
    a, b = _cells(first), _cells(second)
    out = []
    for key in sorted(set(a) | set(b)):
        if key not in a:
            out.append(f"{key[0]}/{key[1]}: missing in first read, {b[key]} in second")
        elif key not in b:
            out.append(f"{key[0]}/{key[1]}: {a[key]} in first read, missing in second")
        elif a[key] != b[key]:
            out.append(f"{key[0]}/{key[1]}: {a[key]} != {b[key]}")
    return out


def ledger_line(first, second):
    """Canonical line to record, or raise if the reads disagree."""
    disagreements = compare_reads(first, second)
    if disagreements:
        raise ValueError("reads disagree, do not record: " + "; ".join(disagreements))
    cells = _cells(first)
    parts = [f"{q}/{s}={cells[(q, s)]}" for q, s in sorted(cells)]
    return "queue-health (two agreeing reads): " + " ".join(parts)
