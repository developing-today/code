#!/usr/bin/env python3
"""org-run dispatch receipt guard (#30376).

Every generic dispatch leaves a receipt binding producer,
command, head, and run id before success is claimed; an empty
command or a receipt-less success is named. Pure core.
"""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class Receipt:
    run_id: int
    producer: str = ""
    command: str = ""
    head_sha: str = ""
    receipt_recorded: bool = False
    success_claimed: bool = False
    exit_code_known: bool = False


def validate(items) -> list:
    f = []
    seen = set()
    for r in items:
        p = f"run {r.run_id}:"
        if r.run_id in seen:
            f.append(f"{p} duplicate dispatch receipt")
        seen.add(r.run_id)
        if not r.producer.strip():
            f.append(f"{p} producer identity required on receipt")
        if not r.command.strip():
            f.append(f"{p} empty dispatch command must be refused, not receipted")
        if not r.head_sha.strip():
            f.append(f"{p} dispatched head SHA required on receipt")
        if r.success_claimed and not r.receipt_recorded:
            f.append(f"{p} success claimed without a dispatch receipt")
        if r.success_claimed and not r.exit_code_known:
            f.append(f"{p} success claimed without a known exit code")
    return f


def _sound():
    return Receipt(1, "fleet-queue-placement", "make check", "abc", True, True, True)


def _self_check():
    assert validate([_sound()]) == []
    assert validate([Receipt(2)])
    print("org_run_dispatch_receipt_guard self-check OK")


if __name__ == "__main__":
    _self_check()
