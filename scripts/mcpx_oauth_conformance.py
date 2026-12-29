#!/usr/bin/env python3
"""mcpx OAuth conformance-row accounting (developing-today/code#1950).

#1950 tracks 61 authorization conformance rows (client and server side)
plus a recorded scope decision and the /mcp unauthenticated-request
gate. This module is the pure accounting model for that matrix so
"done" can be checked mechanically:

- the row count must match the expected total exactly -- a silently
  dropped row is an error, not progress;
- a waived row must carry an individual reason; a bare waiver is
  invalid;
- pending rows are listed, never averaged away;
- completion requires zero pending rows AND the recorded decision AND
  /mcp rejecting unauthenticated requests where required.

Bounded slice of #1950; the OAuth implementation itself stays on the
umbrella.
"""

from __future__ import annotations

from dataclasses import dataclass, field

SIDES = ("client", "server")
STATUSES = ("pass", "waived", "pending")


@dataclass(frozen=True)
class Row:
    row_id: str
    side: str
    spec_version: str
    status: str
    waiver_reason: str | None = None


@dataclass
class Audit:
    errors: list[str] = field(default_factory=list)
    pending: list[str] = field(default_factory=list)
    counts: dict[str, int] = field(default_factory=dict)
    complete: bool = False

    @property
    def ok(self) -> bool:
        return not self.errors


def audit(
    rows: list[Row],
    *,
    expected_total: int = 61,
    decision_recorded: bool,
    mcp_rejects_unauthenticated: bool,
) -> Audit:
    result = Audit()
    if len(rows) != expected_total:
        result.errors.append(
            f"row count {len(rows)} != expected {expected_total} "
            "(dropped or invented rows)"
        )
    seen: set[str] = set()
    for row in rows:
        if row.row_id in seen:
            result.errors.append(f"duplicate row {row.row_id}")
        seen.add(row.row_id)
        if row.side not in SIDES:
            result.errors.append(f"{row.row_id}: unknown side {row.side!r}")
        if row.status not in STATUSES:
            result.errors.append(f"{row.row_id}: unknown status {row.status!r}")
            continue
        result.counts[row.status] = result.counts.get(row.status, 0) + 1
        result.counts[f"{row.side}:{row.status}"] = (
            result.counts.get(f"{row.side}:{row.status}", 0) + 1
        )
        if row.status == "waived" and not (row.waiver_reason or "").strip():
            result.errors.append(f"{row.row_id}: waived without a reason")
        if row.status == "pending":
            result.pending.append(row.row_id)
    if not decision_recorded:
        result.errors.append("OAuth scope decision not recorded")
    if result.pending:
        result.errors.append(
            f"{len(result.pending)} pending rows: {', '.join(sorted(result.pending))}"
        )
    if not mcp_rejects_unauthenticated:
        result.errors.append("/mcp does not reject unauthenticated requests")
    result.complete = result.ok
    return result


def _rows(pending: int = 0, waived: int = 0) -> list[Row]:
    rows: list[Row] = []
    for i in range(61):
        status = "pass"
        reason = None
        if i < pending:
            status = "pending"
        elif i < pending + waived:
            status = "waived"
            reason = "not applicable to stdio transport"
        rows.append(
            Row(
                f"auth/{i:02d}",
                "client" if i % 2 else "server",
                "2025-03-26",
                status,
                reason,
            )
        )
    return rows


def _self_check() -> None:
    done = audit(
        _rows(waived=3), decision_recorded=True, mcp_rejects_unauthenticated=True
    )
    assert done.complete and done.counts["pass"] == 58
    open_audit = audit(
        _rows(pending=2), decision_recorded=True, mcp_rejects_unauthenticated=True
    )
    assert not open_audit.complete and len(open_audit.pending) == 2
    print("mcpx_oauth_conformance self-check ok")


if __name__ == "__main__":
    _self_check()
