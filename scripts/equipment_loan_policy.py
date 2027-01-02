#!/usr/bin/env python3
"""Equipment lending-desk policy core (#22588).

Pure state machine: typed/QR/NFC identification never grants authority,
duplicate scans are idempotent, concurrent offline checkouts conflict
before a second holder is assigned, CSV export omits private borrower
fields unless separately requested, and the public glance card shows
availability only. Host wiring (web/terminal presenters) stays on #22588.
"""

from __future__ import annotations

import csv
import io
from dataclasses import dataclass, field

IDENTIFY_VIA = ("typed", "qr", "nfc")


@dataclass
class Loan:
    item_id: str
    borrower: str
    due: str
    event_id: str
    returned: bool = False


@dataclass
class LoanDesk:
    items: dict[str, str] = field(default_factory=dict)  # id -> name
    loans: dict[str, Loan] = field(default_factory=dict)  # item_id -> active/last loan
    versions: dict[str, int] = field(default_factory=dict)
    seen_events: dict[str, str] = field(default_factory=dict)  # event_id -> outcome

    def add_item(self, item_id: str, name: str) -> None:
        if item_id in self.items:
            raise ValueError(f"duplicate item {item_id}")
        self.items[item_id] = name
        self.versions[item_id] = 0

    def checkout(
        self,
        item_id,
        borrower,
        due,
        event_id,
        via="typed",
        authorized=False,
        base_version=None,
    ):
        if via not in IDENTIFY_VIA:
            return {"ok": False, "refusal": "unknown-identification"}
        if not authorized:
            # A tag/scan identifies; it cannot grant authority.
            return {"ok": False, "refusal": "tag-grants-no-authority"}
        if event_id in self.seen_events:
            return {
                "ok": True,
                "duplicate": True,
                "outcome": self.seen_events[event_id],
            }
        if item_id not in self.items:
            return {"ok": False, "refusal": "unknown-item"}
        if base_version is not None and base_version != self.versions[item_id]:
            return {
                "ok": False,
                "refusal": "offline-conflict",
                "holder": self.loans[item_id].borrower
                if item_id in self.loans
                else None,
            }
        active = self.loans.get(item_id)
        if active and not active.returned:
            return {
                "ok": False,
                "refusal": "already-on-loan",
                "holder": active.borrower,
            }
        self.loans[item_id] = Loan(item_id, borrower, due, event_id)
        self.versions[item_id] += 1
        self.seen_events[event_id] = f"loan:{item_id}:{borrower}"
        return {"ok": True, "duplicate": False, "version": self.versions[item_id]}

    def return_item(self, item_id, event_id, authorized=False, base_version=None):
        if not authorized:
            return {"ok": False, "refusal": "tag-grants-no-authority"}
        if event_id in self.seen_events:
            return {
                "ok": True,
                "duplicate": True,
                "outcome": self.seen_events[event_id],
            }
        loan = self.loans.get(item_id)
        if (
            loan is not None
            and base_version is not None
            and base_version != self.versions[item_id]
        ):
            # A delayed return must refer to the version the offline client saw.
            # Exact retries were recognized before this precondition.
            return {"ok": False, "refusal": "offline-conflict"}
        if loan is None or loan.returned:
            return {"ok": False, "refusal": "not-on-loan"}
        loan.returned = True
        self.versions[item_id] += 1
        self.seen_events[event_id] = f"return:{item_id}"
        return {"ok": True, "duplicate": False, "version": self.versions[item_id]}

    def public_glance(self):
        return [
            {
                "item": i,
                "name": n,
                "available": not (i in self.loans and not self.loans[i].returned),
            }
            for i, n in sorted(self.items.items())
        ]

    def export_csv(self, include_private=False):
        out = io.StringIO()
        cols = ["item", "name", "available", "due"] + (
            ["borrower"] if include_private else []
        )
        w = csv.DictWriter(out, fieldnames=cols)
        w.writeheader()
        for item_id, name in sorted(self.items.items()):
            loan = self.loans.get(item_id)
            active = loan is not None and not loan.returned
            row = {
                "item": item_id,
                "name": name,
                "available": not active,
                "due": loan.due if active else "",
            }
            if include_private:
                row["borrower"] = loan.borrower if active else ""
            w.writerow(row)
        return out.getvalue()

    def snapshot(self):
        return {
            "items": dict(self.items),
            "versions": dict(self.versions),
            "seen_events": dict(self.seen_events),
            "loans": {k: dict(vars(v)) for k, v in self.loans.items()},
        }

    @classmethod
    def restore(cls, snap):
        desk = cls(
            items=dict(snap["items"]),
            versions=dict(snap["versions"]),
            seen_events=dict(snap["seen_events"]),
        )
        desk.loans = {k: Loan(**v) for k, v in snap["loans"].items()}
        return desk


def _self_check():
    d = LoanDesk()
    d.add_item("DRILL-01", "Drill")
    assert d.checkout("DRILL-01", "alice", "2026-12-28", "e1", via="qr")["refusal"]
    assert d.checkout(
        "DRILL-01", "alice", "2026-12-28", "e1", via="qr", authorized=True
    )["ok"]
    assert d.checkout(
        "DRILL-01", "alice", "2026-12-28", "e1", via="typed", authorized=True
    )["duplicate"]
    print("equipment_loan_policy self-check ok")


if __name__ == "__main__":
    _self_check()
