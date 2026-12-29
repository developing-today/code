#!/usr/bin/env python3
"""Guard for #5690: append-stream Supabase->Turso migration readiness.

Only genuinely append-only streams move; consumers must be audited
(heaviest-read table), dual-write must preserve order, jsonb payloads
need an explicit target plan, deletes need a tombstone story.
"""

import json, sys


def evaluate(cfg):
    f = []
    for s in cfg.get("streams", []):
        n = s.get("name", "?")
        ins, upd, dele = s.get("inserts", 0), s.get("updates", 0), s.get("deletes", 0)
        if ins <= 0:
            f.append(f"no-insert-evidence:{n}")
        if upd > 0:
            f.append(f"not-append-only-updates:{n}")
        if dele > max(10, ins // 1000) and not s.get("tombstone_plan"):
            f.append(f"deletes-without-tombstone-plan:{n}")
        if not s.get("consumers_audited"):
            f.append(f"consumers-unaudited:{n}")
        if not s.get("dual_write"):
            f.append(f"dual-write-missing:{n}")
        if not s.get("ordering_key"):
            f.append(f"ordering-key-missing:{n}")
        if s.get("payload_jsonb") and not s.get("jsonb_plan"):
            f.append(f"jsonb-without-plan:{n}")
        if s.get("needs_cross_row_txn"):
            f.append(f"cross-row-txn-unsuitable:{n}")
        if not s.get("partition"):
            f.append(f"partition-undeclared:{n}")
    if cfg.get("cutover") and not cfg.get("rollback_plan"):
        f.append("cutover-without-rollback")
    return sorted(set(f))


def main():
    if "--self-check" in sys.argv or len(sys.argv) == 1:
        ok = {
            "streams": [
                {
                    "name": "agent.events",
                    "inserts": 159546,
                    "updates": 0,
                    "deletes": 3,
                    "consumers_audited": True,
                    "dual_write": True,
                    "ordering_key": "id",
                    "partition": "day",
                }
            ]
        }
        assert evaluate(ok) == [], evaluate(ok)
        print("append_stream_migration_guard self-check ok")
        return 0
    print(json.dumps(evaluate(json.load(sys.stdin))))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
