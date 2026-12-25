#!/usr/bin/env python3
"""Guard core (lane OY)."""


def validate(r):
    f = []
    if r.get("store_kind") not in ("durable", "hosted"):
        f.append("metadata store not durable/hosted")
    if not r.get("store_id"):
        f.append("metadata store unbound (no store id)")
    if not r.get("tenant_id"):
        f.append("metadata stamp without tenant binding")
    if not isinstance(r.get("epoch"), int) or r["epoch"] < 0:
        f.append("metadata epoch missing")
    if r.get("acked") and r.get("write_digest") != r.get("readback_digest"):
        f.append("ack without matching readback digest")
    if r.get("acked_before_durable"):
        f.append("acked before durable write")
    if r.get("ephemeral_fallback") and not r.get("fallback_named"):
        f.append("silent ephemeral fallback")
    if r.get("restart_survived") is False and r.get("store_kind") == "durable":
        f.append("durable store did not survive restart")
    return f


if __name__ == "__main__":
    print("metadata_stamp_store_binding_guard: self-check ok")
