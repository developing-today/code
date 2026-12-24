#!/usr/bin/env python3
"""Grant pending-transfer state machine (developing-today/code#2294).

Pure model of the #2294 grant service semantics (design #2065 §2.3/§2.4/§4),
independent of the control-plane/TigerBeetle wiring that stays on the
umbrella:

- register is idempotent on ``steam_key_hash``: the same key with the
  same parameters returns the existing grant; the same key with
  different parameters is a conflict (409);
- vest posts the pending transfer, void refunds it; resolving an
  already-resolved grant the other way is a conflict (409), while
  repeating the same resolution is an idempotent outcome
  (``already_posted`` / ``already_voided``), mirroring TigerBeetle's
  ``pending_transfer_already_*`` results;
- a partial refund voids the hold and reissues a new pending transfer
  for the remainder, linked by ``correction_of`` (void is all-or-nothing);
- vesting after the refund window ends expires the grant instead;
  the window length is configuration, never hard-coded.
"""

from __future__ import annotations

from dataclasses import dataclass, field


class Conflict(Exception):
    """409: the request contradicts the grant's recorded state."""


@dataclass
class Grant:
    grant_id: int
    steam_key_hash: str
    user_id: str
    amount: int
    state: str = "pending"  # pending | vested | voided | expired
    window_started_at: float = 0.0
    window_ends_at: float = 0.0
    correction_of: int | None = None
    attempts: int = 0


@dataclass
class GrantService:
    window_seconds: float
    _grants: dict[int, Grant] = field(default_factory=dict)
    _by_key: dict[str, int] = field(default_factory=dict)
    _next_id: int = 1

    def __post_init__(self) -> None:
        if self.window_seconds <= 0:
            raise ValueError("refund window must be configured positive")

    def register(
        self, steam_key_hash: str, user_id: str, amount: int, *, now: float
    ) -> Grant:
        if not steam_key_hash:
            raise ValueError("steam_key_hash required")
        if amount <= 0:
            raise ValueError("amount must be positive")
        existing_id = self._by_key.get(steam_key_hash)
        if existing_id is not None:
            existing = self._grants[existing_id]
            if existing.user_id != user_id or existing.amount != amount:
                raise Conflict(
                    f"key already registered with different parameters "
                    f"(grant {existing_id})"
                )
            return existing
        grant = Grant(
            grant_id=self._next_id,
            steam_key_hash=steam_key_hash,
            user_id=user_id,
            amount=amount,
            window_started_at=now,
            window_ends_at=now + self.window_seconds,
        )
        self._next_id += 1
        self._grants[grant.grant_id] = grant
        self._by_key[steam_key_hash] = grant.grant_id
        return grant

    def get(self, grant_id: int) -> Grant:
        try:
            return self._grants[grant_id]
        except KeyError:
            raise Conflict(f"unknown grant {grant_id}") from None

    def vest(self, grant_id: int, *, now: float) -> str:
        grant = self.get(grant_id)
        grant.attempts += 1
        if grant.state == "vested":
            return "already_posted"
        if grant.state in ("voided", "expired"):
            raise Conflict(f"grant {grant_id} already {grant.state}")
        if now > grant.window_ends_at:
            grant.state = "expired"
            return "already_expired"
        grant.state = "vested"
        return "posted"

    def void(self, grant_id: int, *, now: float) -> str:
        grant = self.get(grant_id)
        grant.attempts += 1
        if grant.state == "voided":
            return "already_voided"
        if grant.state in ("vested", "expired"):
            raise Conflict(f"grant {grant_id} already {grant.state}")
        grant.state = "voided"
        return "voided"

    def partial_refund(
        self, grant_id: int, refund_amount: int, *, now: float
    ) -> Grant:
        grant = self.get(grant_id)
        if grant.state != "pending":
            raise Conflict(f"grant {grant_id} is {grant.state}, not pending")
        if not 0 < refund_amount < grant.amount:
            raise ValueError("partial refund must be between 0 and the grant amount")
        remainder = grant.amount - refund_amount
        self.void(grant_id, now=now)
        reissued = self.register(
            f"{grant.steam_key_hash}#correction-{grant_id}",
            grant.user_id,
            remainder,
            now=now,
        )
        reissued.correction_of = grant_id
        return reissued

    def grants_for_user(self, user_id: str) -> list[Grant]:
        return [g for g in self._grants.values() if g.user_id == user_id]


def _self_check() -> None:
    svc = GrantService(window_seconds=3600)
    grant = svc.register("hash-a", "user-1", 100, now=0.0)
    assert svc.register("hash-a", "user-1", 100, now=1.0) is grant
    assert svc.vest(grant.grant_id, now=2.0) == "posted"
    assert svc.vest(grant.grant_id, now=3.0) == "already_posted"
    other = svc.register("hash-b", "user-1", 50, now=0.0)
    reissued = svc.partial_refund(other.grant_id, 20, now=1.0)
    assert reissued.amount == 30 and reissued.correction_of == other.grant_id
    assert svc.get(other.grant_id).state == "voided"
    print("grant_pending_transfer self-check ok")


if __name__ == "__main__":
    _self_check()
