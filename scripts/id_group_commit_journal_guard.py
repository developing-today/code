#!/usr/bin/env python3
"""Guard for #22003: waiter-coalescing zero-loss group commit and
O(1)-memory streaming journal compaction (id-worlds).

Waiters coalesce into one durable commit; no waiter is acknowledged
before the commit covering its entry is durable (zero loss), entry
order is preserved, and compaction streams with a buffer bound that
does not grow with journal size.
"""

import sys

MAX_BUFFER_BYTES = 8 * 1024 * 1024


def validate(record):
    findings = []
    if not record.get("waiter_coalescing"):
        findings.append("waiters not coalesced into group commits")
    if record.get("ack_before_durable"):
        findings.append("waiter acked before durable commit (loss window)")
    if not record.get("fsync_before_ack"):
        findings.append("no fsync/durability barrier before ack")
    if not record.get("order_preserved"):
        findings.append("journal entry order not preserved across commit")
    if record.get("partial_batch_acked"):
        findings.append("partial batch acked as committed")
    if record.get("compaction") != "streaming":
        findings.append("compaction is not streaming")
    buf = record.get("compaction_buffer_bytes")
    if buf is None or buf <= 0 or buf > MAX_BUFFER_BYTES:
        findings.append("compaction buffer not bounded O(1)")
    if record.get("buffer_scales_with_journal"):
        findings.append("compaction buffer scales with journal size")
    batch = record.get("max_batch_entries")
    if batch is None or batch <= 0:
        findings.append("group-commit batch size unbounded")
    wait = record.get("max_coalesce_wait_ms")
    if wait is None or wait < 0:
        findings.append("coalesce wait unbounded (latency tail)")
    if not record.get("crash_recovery_replays_unacked"):
        findings.append("crash recovery does not replay unacked entries")
    return findings


def _good():
    return {
        "waiter_coalescing": True,
        "ack_before_durable": False,
        "fsync_before_ack": True,
        "order_preserved": True,
        "partial_batch_acked": False,
        "compaction": "streaming",
        "compaction_buffer_bytes": 1024 * 1024,
        "buffer_scales_with_journal": False,
        "max_batch_entries": 512,
        "max_coalesce_wait_ms": 5,
        "crash_recovery_replays_unacked": True,
    }


def main():
    assert validate(_good()) == []
    bad = dict(_good(), ack_before_durable=True)
    assert validate(bad), "ack before durable must be flagged"
    print("id_group_commit_journal_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
