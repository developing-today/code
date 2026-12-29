#!/usr/bin/env python3
"""Idempotency identity + stable structured receipts (code#9513).

Pure core: a key binds to exactly one payload digest; a replay of
the same key+payload returns the original receipt unchanged; the
same key with a different payload is a conflict, never a second
effect. In-progress claims carry a fencing token so a stale worker
cannot finalise over a newer claim. Receipts expire explicitly.
"""

from __future__ import annotations
import hashlib, json
from copy import deepcopy
from dataclasses import dataclass, field


def digest(payload) -> str:
    canon = json.dumps(payload, sort_keys=True, separators=(",", ":"))
    return hashlib.sha256(canon.encode()).hexdigest()


@dataclass
class Receipt:
    key: str
    payload_digest: str
    state: str  # in-progress|done
    result: object = None
    fence: int = 1
    expires: float = 0.0


@dataclass
class Ledger:
    receipts: dict = field(default_factory=dict)
    ttl_s: float = 86400.0

    def claim(self, key, payload, *, now):
        """(verdict, receipt): new | replay | conflict | in-progress."""
        if not key or len(key) > 255:
            return ("conflict", None)
        d = digest(payload)
        r = self.receipts.get(key)
        if r is not None and r.expires and now >= r.expires:
            del self.receipts[key]
            r = None
        if r is None:
            r = Receipt(key, d, "in-progress", expires=now + self.ttl_s)
            self.receipts[key] = r
            return ("new", r)
        if r.payload_digest != d:
            return ("conflict", r)
        return ("replay" if r.state == "done" else "in-progress", r)

    def finalise(self, key, *, fence, result):
        """Only the current fence may finalise; stale workers lose."""
        r = self.receipts.get(key)
        if r is None or r.fence != fence:
            return ("refused", r)
        if r.state == "done":
            return ("replay", r)  # result is immutable once done
        r.state, r.result = "done", deepcopy(result)
        return ("done", r)

    def reclaim(self, key, *, now, stale_after_s):
        """Take over an abandoned in-progress claim, bumping fence."""
        r = self.receipts.get(key)
        if r is None or r.state == "done":
            return ("refused", r)
        if now < r.expires - self.ttl_s + stale_after_s:
            return ("refused", r)  # not stale yet
        r.fence += 1
        return ("reclaimed", r)


def receipt_view(r):
    """Stable wire shape: same receipt, same bytes, every replay."""
    return {
        "key": r.key,
        "digest": r.payload_digest,
        "state": r.state,
        "result": deepcopy(r.result),
        "fence": r.fence,
    }


if __name__ == "__main__":
    led = Ledger()
    v, r = led.claim("k1", {"a": 1}, now=0)
    assert v == "new" and led.finalise("k1", fence=r.fence, result=42)[0] == "done"
    assert led.claim("k1", {"a": 1}, now=1)[0] == "replay"
    print("idempotency_receipts self-check ok")
