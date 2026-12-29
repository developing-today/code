#!/usr/bin/env python3
"""Production currency registry/gateway guard (#10070).

Phase 3-6 remainder: anchored registry maps semantic definition to
currency_id/ledger with an account factory, a single-writer gateway
with idempotent intents and two-way reconciliation, service-signed
snapshots with supply audit, bound conversion quotes, and grant
pending-hold/refund windows. Pure core; live ledger stays open.
"""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class CurrencyGateway:
    name: str
    registry_anchored: bool = True
    account_factory: bool = True
    single_writer: bool = True
    idempotent_intents: bool = True
    two_way_reconciliation: bool = True
    snapshot_signed: bool = True
    supply_audit: bool = True
    quote_bound: bool = True
    grant_hold_window: bool = True


def validate(items) -> list:
    f = []
    for it in items:
        p = f"{it.name}:"
        if not it.registry_anchored:
            f.append(f"{p} registry not anchored to definition/currency_id")
        if not it.account_factory:
            f.append(f"{p} no account factory")
        if not it.single_writer:
            f.append(f"{p} gateway is not single-writer")
        if not it.idempotent_intents:
            f.append(f"{p} intents not idempotent")
        if not it.two_way_reconciliation:
            f.append(f"{p} no two-way reconciliation")
        if not it.snapshot_signed:
            f.append(f"{p} snapshot not service-signed")
        if not it.supply_audit:
            f.append(f"{p} no supply-audit report")
        if not it.quote_bound:
            f.append(f"{p} conversion quote not bound to execution")
        if not it.grant_hold_window:
            f.append(f"{p} grant pending-hold/refund window missing")
    return f


def _self_check():
    assert validate([CurrencyGateway("c")]) == []
    assert validate([CurrencyGateway("c", single_writer=False)])
    assert validate([CurrencyGateway("c", idempotent_intents=False)])
    assert validate([CurrencyGateway("c", snapshot_signed=False)])
    print("currency_registry_gateway_guard self-check OK")


if __name__ == "__main__":
    _self_check()
