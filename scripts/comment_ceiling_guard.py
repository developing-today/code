#!/usr/bin/env python3
"""Guard against ledger issues hitting GitHub's comment ceiling (code#26732).

GitHub disables commenting on issues with more than 2500 comments. A
per-PR ledger that discovers this only when its next receipt post fails
is blocked mid-packet. This pure core judges a ledger target's state:
approaching the ceiling without a continuation target is a finding
before it becomes a hard stop, a continuation must itself have
capacity and be linked from the umbrella, and duplicate receipts are
never acceptable. Malformed counts fail closed.
"""

CEILING = 2500
WARN_AT = 2400


def _valid_count(value):
    return isinstance(value, int) and not isinstance(value, bool) and value >= 0


def evaluate(state):
    """Return a list of finding codes for a ledger-target state dict.

    Keys: comment_count, continuation_issue (int|None),
    continuation_comment_count (int|None), umbrella_linked (bool),
    duplicate_receipt (bool), commenting_disabled (bool).
    """
    findings = []
    count = state.get("comment_count")
    if not _valid_count(count):
        return ["malformed-comment-count"]
    continuation = state.get("continuation_issue")
    cont_count = state.get("continuation_comment_count")
    if continuation is not None and not _valid_count(cont_count):
        findings.append("malformed-continuation-count")
        cont_count = None
    if count >= CEILING and continuation is None:
        findings.append("ceiling-reached-no-continuation")
    elif count >= WARN_AT and continuation is None:
        findings.append("approaching-ceiling-no-continuation")
    if cont_count is not None and cont_count >= CEILING:
        findings.append("continuation-also-at-ceiling")
    elif cont_count is not None and cont_count >= WARN_AT:
        findings.append("continuation-approaching-ceiling")
    if continuation is not None and not state.get("umbrella_linked"):
        findings.append("continuation-not-linked-from-umbrella")
    if state.get("duplicate_receipt"):
        findings.append("duplicate-receipt")
    if state.get("commenting_disabled") and count < CEILING:
        # Disabled below the ceiling is not the ceiling: investigate,
        # do not retry the post blindly.
        findings.append("commenting-disabled-below-ceiling")
    return findings


def _self_check():
    base = {
        "comment_count": 10,
        "continuation_issue": None,
        "continuation_comment_count": None,
        "umbrella_linked": False,
        "duplicate_receipt": False,
        "commenting_disabled": False,
    }
    assert evaluate(base) == []
    assert evaluate({**base, "comment_count": 2500}) == [
        "ceiling-reached-no-continuation"
    ]
    print("comment_ceiling_guard self-check ok")


if __name__ == "__main__":
    _self_check()
