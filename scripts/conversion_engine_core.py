#!/usr/bin/env python3
"""ID conversion engine core (#5536, design #2063).

Pure core: linked transfer pairs (debit/credit legs bound under one
pair id, issued once, bound to an authorised rate quote) and rate
authorisation (accept only a fresh, in-bounds quote for the exact
pair/amounts; reject stale, mismatched, or replayed authorisations).
Gateway wiring stays with the umbrella.
"""

from __future__ import annotations
import hashlib, math


class ConversionError(ValueError):
    pass


def _pos(x, label):
    if (
        isinstance(x, bool)
        or not isinstance(x, (int, float))
        or not math.isfinite(x)
        or x <= 0
    ):
        raise ConversionError(f"{label} must be positive and finite")
    return x


class ConversionEngine:
    def __init__(self, *, max_rate_age=300, max_amount=1_000_000):
        self.max_rate_age, self.max_amount = max_rate_age, max_amount
        self.pairs = {}  # pair_id -> pair dict
        self.authorisations = {}  # auth_id -> pair_id

    def quote(self, *, pair_id, src, dst, amount_in, rate, quoted_at):
        _pos(amount_in, "amount_in")
        _pos(rate, "rate")
        if amount_in > self.max_amount:
            raise ConversionError("amount exceeds engine bound")
        if src == dst:
            raise ConversionError("conversion needs distinct assets")
        if pair_id in self.pairs:
            raise ConversionError("pair id already issued")
        pair = {
            "pair_id": pair_id,
            "src": src,
            "dst": dst,
            "amount_in": amount_in,
            "rate": rate,
            "amount_out": round(amount_in * rate, 8),
            "quoted_at": quoted_at,
            "state": "quoted",
            "legs": [
                {"leg": "debit", "asset": src, "amount": amount_in},
                {"leg": "credit", "asset": dst, "amount": round(amount_in * rate, 8)},
            ],
        }
        self.pairs[pair_id] = pair
        return pair

    def authorise(self, *, pair_id, auth_id, amount_in, rate, now, authoriser):
        pair = self.pairs.get(pair_id)
        if pair is None or pair["state"] != "quoted":
            raise ConversionError("no quoted pair to authorise")
        if auth_id in self.authorisations:
            raise ConversionError("authorisation replay refused")
        if amount_in != pair["amount_in"] or rate != pair["rate"]:
            raise ConversionError("authorisation must bind exact quote")
        if now - pair["quoted_at"] > self.max_rate_age or now < pair["quoted_at"]:
            raise ConversionError("rate quote stale")
        if not authoriser:
            raise ConversionError("named authoriser required")
        self.authorisations[auth_id] = pair_id
        pair["state"] = "authorised"
        pair["auth_id"] = auth_id
        pair["binding"] = hashlib.sha256(
            f"{pair_id}\0{auth_id}\0{rate}".encode()
        ).hexdigest()[:32]
        return pair

    def settle(self, pair_id):
        pair = self.pairs.get(pair_id)
        if pair is None or pair["state"] != "authorised":
            raise ConversionError("only an authorised pair settles")
        pair["state"] = "settled"
        return pair["legs"]


if __name__ == "__main__":
    e = ConversionEngine()
    e.quote(pair_id="p1", src="A", dst="B", amount_in=10, rate=2, quoted_at=0)
    e.authorise(
        pair_id="p1", auth_id="a1", amount_in=10, rate=2, now=10, authoriser="op"
    )
    assert e.settle("p1")[1]["amount"] == 20
    print("conversion_engine_core self-check ok")
