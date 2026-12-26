#!/usr/bin/env python3
"""Guard: migration, backfill and rollback validation (#9489).

Migrations are additive, dual-read covers old and new shapes during the
transition, backfill is idempotent and resumable with count/checksum
parity proven before cutover, rollback is rehearsed (including after
remote effects) and no destructive drop lands before the soak period and
hosted conformance evidence.
"""

import sys


def validate(rec):
    f = []
    if not rec.get("additive_only"):
        f.append("migration is not additive-only")
    if not rec.get("dual_read"):
        f.append("dual-read of old/new shapes missing during transition")
    if not rec.get("backfill_idempotent"):
        f.append("backfill is not idempotent")
    if not rec.get("backfill_resumable"):
        f.append("backfill is not resumable from a cursor")
    if rec.get("source_count") != rec.get("target_count"):
        f.append("backfill count parity not proven")
    if not rec.get("checksum_parity"):
        f.append("backfill checksum parity not proven")
    if not rec.get("rollback_rehearsed"):
        f.append("rollback not rehearsed")
    if rec.get("remote_effects") and not rec.get("rollback_covers_remote_effects"):
        f.append("rollback does not cover remote effects")
    if rec.get("destructive_drop") and not (
        rec.get("soak_days", 0) >= 7 and rec.get("hosted_conformance")
    ):
        f.append("destructive drop before soak/hosted conformance")
    if rec.get("cutover") and not rec.get("parity_evidence"):
        f.append("cutover without parity evidence")
    return f


GOOD = {
    "additive_only": True,
    "dual_read": True,
    "backfill_idempotent": True,
    "backfill_resumable": True,
    "source_count": 1000,
    "target_count": 1000,
    "checksum_parity": True,
    "rollback_rehearsed": True,
    "remote_effects": True,
    "rollback_covers_remote_effects": True,
    "destructive_drop": False,
    "soak_days": 14,
    "hosted_conformance": True,
    "cutover": True,
    "parity_evidence": True,
}

if __name__ == "__main__":
    assert validate(GOOD) == [], validate(GOOD)
    print("migration_backfill_rollback_guard self-check OK")
