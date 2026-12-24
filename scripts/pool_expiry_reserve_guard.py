#!/usr/bin/env python3
"""Guard pool expiry ordering while preserving a protected final reserve (#18656)."""


def evaluate(chain):
    findings, notes = [], []
    names = [p.get("name") for p in chain]
    if len(names) != len(set(names)):
        findings.append("duplicate pool in chain")
    for i, pool in enumerate(chain):
        if pool.get("reserve") and i != len(chain) - 1:
            findings.append(f"reserve {pool.get('name')} is not last")
        if pool.get("expires_at") is None:
            notes.append(f"{pool.get('name')}: expiry unknown")
        if pool.get("stale"):
            notes.append(f"{pool.get('name')}: expiry stale")
    for a, b in zip(chain, chain[1:]):
        ea, eb = a.get("expires_at"), b.get("expires_at")
        if ea is None or eb is None or a.get("stale") or b.get("stale"):
            continue
        if ea > eb:
            if b.get("reserve"):
                notes.append(
                    f"policy override: reserve {b.get('name')} kept last despite earlier expiry"
                )
            else:
                findings.append(
                    f"{b.get('name')} expires before {a.get('name')} but is tried after it"
                )
    return {"findings": findings, "notes": notes}


def self_check():
    r = evaluate(
        [
            {"name": "a", "expires_at": 10},
            {"name": "sol", "expires_at": 5, "reserve": True},
        ]
    )
    assert not r["findings"] and r["notes"]
    return True


if __name__ == "__main__":
    self_check()
    print("pool_expiry_reserve_guard self-check ok")
