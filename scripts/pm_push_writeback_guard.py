"""Guard for #14043 PM push answer write-back to the queue broker."""


def validate(r):
    f = []
    if r.get("source") != "broker":
        f.append("not-broker-sourced: a phone tap applies only broker-sourced decides")
    if not r.get("authenticated"):
        f.append("unauthenticated-tap: write-back requires an authenticated tap")
    if r.get("already_applied") and r.get("apply_again"):
        f.append("double-apply: duplicate tap must be idempotent, never re-apply")
    if r.get("decide_expired"):
        f.append("expired-decide: stale/expired decide must be refused, not applied")
    if r.get("decide_superseded"):
        f.append(
            "superseded-decide: a superseded decide must not overwrite the newer one"
        )
    if not r.get("idempotency_key"):
        f.append("no-idempotency-key: write-back needs an idempotency key")
    if r.get("offline_replay") and not r.get("replay_order_preserved"):
        f.append("replay-order: offline taps replay in original order")
    if r.get("applied") and not r.get("broker_ack"):
        f.append("no-broker-ack: applied write-back needs broker acknowledgement")
    return f


def self_check():
    ok = {
        "source": "broker",
        "authenticated": True,
        "idempotency_key": "k1",
        "applied": True,
        "broker_ack": True,
    }
    assert validate(ok) == []
    assert validate({}) != []
    print("pm_push_writeback_guard self-check ok")


if __name__ == "__main__":
    self_check()
