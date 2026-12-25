#!/usr/bin/env python3
"""Nix cache as content store benchmark guard (#9521).

The gate is measurement: space, per-derivation eval overhead, and
complex-flake behaviour across compiler x store-backend x resolver
pairings, recorded before committing. A wash with no significant
downside keeps the design for option value. Surface: pruning per
consumer kind, retention/usage admin, ACL'd trusted sharing, and
per-tenant derivation lists as complete backups. Pure core.
"""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class ContentStoreBench:
    name: str
    measured_before_commit: bool = True
    space_measured: bool = True
    eval_overhead_measured: bool = True
    flake_behaviour_measured: bool = True
    matrix_complete: bool = True
    wash_kept_for_option_value: bool = True
    prune_per_consumer: bool = True
    acl_sharing: bool = True
    tenant_backup_list: bool = True


def validate(items) -> list:
    f = []
    for it in items:
        p = f"{it.name}:"
        if not it.measured_before_commit:
            f.append(f"{p} committed before benchmark measurement")
        if not it.space_measured:
            f.append(f"{p} space not measured")
        if not it.eval_overhead_measured:
            f.append(f"{p} per-derivation eval overhead not measured")
        if not it.flake_behaviour_measured:
            f.append(f"{p} complex-flake behaviour not measured")
        if not it.matrix_complete:
            f.append(f"{p} compiler/store/resolver matrix incomplete")
        if not it.wash_kept_for_option_value:
            f.append(f"{p} wash dropped despite option value")
        if not it.prune_per_consumer:
            f.append(f"{p} no pruning to final artefacts per consumer")
        if not it.acl_sharing:
            f.append(f"{p} trusted sharing without ACLs")
        if not it.tenant_backup_list:
            f.append(f"{p} per-tenant derivation backup list missing")
    return f


def _self_check():
    assert validate([ContentStoreBench("n")]) == []
    assert validate([ContentStoreBench("n", measured_before_commit=False)])
    assert validate([ContentStoreBench("n", matrix_complete=False)])
    assert validate([ContentStoreBench("n", acl_sharing=False)])
    print("nix_content_store_benchmark_guard self-check OK")


if __name__ == "__main__":
    _self_check()
