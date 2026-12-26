#!/usr/bin/env python3
"""pm-console edge write policy core (#12518).

Bounded slice: writes the Cloudflare edge performs while the laptop is away
(queue operations, GitHub operations). Every edge write must be idempotent
under retry, attributed to the edge (never impersonating the laptop), and
reconcilable when the laptop returns — a conflicting laptop-side state wins
only through a recorded decision, never a silent overwrite either way.
Live wiring stays open.
"""

from __future__ import annotations

import sys

ALLOWED_OPS = {
    "queue-enqueue",
    "queue-claim",
    "queue-complete",
    "github-comment",
    "github-label",
    "github-issue-create",
}


def validate_edge_write(op: dict) -> list[str]:
    findings: list[str] = []
    if op.get("kind") not in ALLOWED_OPS:
        findings.append(f"edge write kind not allowlisted: {op.get('kind')!r}")
    if not op.get("idempotency_key"):
        findings.append(
            "edge write without idempotency key refused "
            "(retry after a timeout must not double-apply)"
        )
    if op.get("actor") != "pm-console-edge":
        findings.append(
            "edge writes must be attributed to pm-console-edge, "
            "never impersonating the laptop or Drew"
        )
    if not op.get("laptop_stale_confirmed"):
        findings.append("edge writes only after laptop staleness is confirmed")
    if op.get("kind") == "queue-complete" and not op.get("evidence_ref"):
        findings.append("edge queue-complete needs an evidence reference")
    if op.get("destructive"):
        findings.append("destructive edge writes refused while laptop is away")
    if not op.get("journal_entry"):
        findings.append(
            "every edge write needs a journal entry for laptop-return reconciliation"
        )
    return findings


def reconcile(edge_ops: list[dict], laptop_state: dict) -> tuple[list[dict], list[str]]:
    """Return (ops to replay/keep, findings). Duplicate keys collapse;
    conflicts with laptop state are named, never silently resolved."""
    findings: list[str] = []
    seen: dict[str, dict] = {}
    kept: list[dict] = []
    for op in edge_ops:
        key = op.get("idempotency_key")
        if not key:
            findings.append("journal op without idempotency key cannot reconcile")
            continue
        if key in seen:
            if seen[key].get("payload_hash") != op.get("payload_hash"):
                findings.append(
                    f"idempotency key {key} reused with different payload: "
                    "both refused pending a recorded decision"
                )
            continue
        seen[key] = op
        target = op.get("target")
        if target and laptop_state.get(target) not in (None, op.get("base_state")):
            findings.append(
                f"conflict on {target}: laptop state moved since edge write; "
                "recorded decision required, no silent overwrite"
            )
            continue
        kept.append(op)
    return kept, findings


def _self_check() -> int:
    op = {
        "kind": "queue-enqueue",
        "idempotency_key": "k1",
        "actor": "pm-console-edge",
        "laptop_stale_confirmed": True,
        "journal_entry": True,
        "target": "task-1",
        "base_state": "open",
        "payload_hash": "h1",
    }
    assert validate_edge_write(op) == []
    assert validate_edge_write(dict(op, actor="laptop"))
    kept, findings = reconcile([op, dict(op)], {"task-1": "open"})
    assert kept == [op] and findings == []
    kept, findings = reconcile([op], {"task-1": "done"})
    assert kept == [] and findings
    print("pm_console_edge_write_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
