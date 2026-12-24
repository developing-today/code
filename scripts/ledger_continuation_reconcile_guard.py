#!/usr/bin/env python3
"""Ledger continuation reconciliation guard (#26732).

Tracker #13879 hit GitHub's 2,500-comment ceiling, so receipts moved
to a continuation ledger. This pure core pins reconciliation: the
original at/over ceiling accepts no new receipts; the continuation
must have capacity and be umbrella-linked; the union of receipt PRs
across both ledgers has no duplicates and no gaps against the packet
set; resume is only at the exact next packet PR, read back from the
continuation.
"""

CEILING = 2500


def judge_target(comment_count, is_continuation, umbrella_linked):
    if comment_count >= CEILING and not is_continuation:
        return "ceilinged", (
            "ledger at %d comments; new receipts must go to the "
            "continuation" % comment_count
        )
    if is_continuation and not umbrella_linked:
        return "unlinked", "continuation ledger not linked from umbrella"
    if is_continuation and comment_count >= CEILING:
        return "ceilinged", "continuation itself at ceiling; chain again"
    return "ok", ""


def reconcile(packet_prs, original_receipts, continuation_receipts):
    findings = []
    seen = {}
    for source, receipts in (
        ("original", original_receipts),
        ("continuation", continuation_receipts),
    ):
        for pr in receipts:
            if pr in seen:
                findings.append(
                    "duplicate receipt PR #%d (%s and %s)" % (pr, seen[pr], source)
                )
            seen[pr] = source
    for pr in packet_prs:
        if pr not in seen:
            findings.append("missing receipt for packet PR #%d" % pr)
    for pr in seen:
        if pr not in packet_prs:
            findings.append("receipt PR #%d not in packet set" % pr)
    return findings


def judge_resume(next_packet_pr, readback_pr, target_is_continuation):
    if not target_is_continuation:
        return "wrong-target", "resume readback must come from continuation"
    if readback_pr != next_packet_pr:
        return "wrong-packet", (
            "resume at PR #%r, expected exact next packet #%r"
            % (readback_pr, next_packet_pr)
        )
    return "ok", ""


def _self_check():
    assert judge_target(2500, False, True)[0] == "ceilinged"
    assert judge_target(10, True, False)[0] == "unlinked"
    assert reconcile([1, 2], [1], [2]) == []
    assert reconcile([1, 2], [1], [1, 2])
    assert judge_resume(14206, 14206, True)[0] == "ok"
    print("ledger_continuation_reconcile_guard self-check ok")


if __name__ == "__main__":
    _self_check()
