#!/usr/bin/env python3
"""Fail-closed checks for an issue-comment continuation ledger (#26732)."""

from __future__ import annotations

from collections import Counter
from typing import Any, Iterable, Mapping


def assess_ledger(
    *,
    original_comments: int,
    continuation_comments: int,
    packet_target: str,
    required_prs: Iterable[int],
    receipts: Iterable[Mapping[str, Any]],
    linked_from_umbrella: bool,
    ceiling: int = 2500,
    reserve_comments: int = 25,
) -> dict[str, Any]:
    """Classify whether a packet may write its receipts to the continuation.

    The original tracker is never rewritten.  Once it reaches GitHub's
    comment ceiling, a packet still naming it is blocked rather than being
    allowed to claim completion without a durable receipt.
    """
    findings: list[str] = []
    notes: list[str] = []
    required = list(required_prs)
    receipt_rows = list(receipts)

    if ceiling <= 0 or reserve_comments < 0 or reserve_comments >= ceiling:
        findings.append("invalid_ceiling_or_reserve")
    if original_comments < 0 or continuation_comments < 0:
        findings.append("negative_comment_count")
    if len(required) != len(set(required)):
        findings.append("duplicate_required_pr")
    if any(
        not isinstance(pr, int) or isinstance(pr, bool) or pr <= 0 for pr in required
    ):
        findings.append("invalid_required_pr")

    if original_comments >= ceiling:
        notes.append("original_at_comment_ceiling")
        if packet_target != "continuation":
            findings.append("packet_still_targets_ceilinged_original")
    elif packet_target not in {"original", "continuation"}:
        findings.append("unknown_packet_target")

    if continuation_comments >= ceiling - reserve_comments:
        findings.append("continuation_near_comment_ceiling")
    if not linked_from_umbrella:
        findings.append("continuation_not_linked_from_umbrella")

    receipt_prs: list[Any] = []
    for row in receipt_rows:
        pr = row.get("pr")
        receipt_prs.append(pr)
        if not row.get("label"):
            findings.append(f"receipt_missing_label:{pr}")
        evidence = row.get("evidence_url")
        if not isinstance(evidence, str) or not evidence.startswith("https://"):
            findings.append(f"receipt_missing_evidence:{pr}")

    counts = Counter(receipt_prs)
    for pr in required:
        if counts[pr] == 0:
            findings.append(f"missing_receipt:{pr}")
        elif counts[pr] > 1:
            findings.append(f"duplicate_receipt:{pr}")
    for pr in counts:
        if pr not in required:
            findings.append(f"unexpected_receipt:{pr}")

    return {
        "status": "ready" if not findings else "blocked",
        "findings": sorted(set(findings)),
        "notes": notes,
        "required_count": len(required),
        "receipt_count": len(receipt_rows),
    }


def _self_check() -> None:
    result = assess_ledger(
        original_comments=2500,
        continuation_comments=213,
        packet_target="continuation",
        required_prs=[14206],
        receipts=[
            {
                "pr": 14206,
                "label": "audit:complete",
                "evidence_url": "https://example.invalid/r",
            }
        ],
        linked_from_umbrella=True,
    )
    assert result["status"] == "ready", result
    print("continuation_ledger_guard self-check ok")


if __name__ == "__main__":
    _self_check()
