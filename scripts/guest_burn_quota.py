#!/usr/bin/env python3
"""Guest-burn admission and per-account quotas (#22152, IDEA-0097).

Fair use is enforced by guest-burn admission and per-account quotas:
usage by a guest (an unauthenticated or delegated visitor acting under
a grant) burns against the *sponsoring account's* quota, never against
a free-floating guest pool, so spinning up guests cannot mint quota.
Admission is atomic -- a burn that would exceed the account's window
budget is refused whole, never partially recorded -- and every burn
carries the grant id it was made under, so provider use is auditable
as part of the grant. Windows are fixed-length and reset cleanly;
usage from an expired window never leaks into the next. Pure policy
core; host wiring (provider metering, ceilings, audit log) remains
on #22152.
"""

import sys

DEFAULT_WINDOW_SECONDS = 3600
DEFAULT_ACCOUNT_BUDGET = 1000
# A single guest may burn at most this share of the sponsor's budget,
# so one guest cannot starve the account's own use.
GUEST_SHARE = 0.5


class QuotaLedger:
    def __init__(
        self,
        budget=DEFAULT_ACCOUNT_BUDGET,
        window=DEFAULT_WINDOW_SECONDS,
        guest_share=GUEST_SHARE,
    ):
        if budget <= 0 or window <= 0:
            raise ValueError("budget and window must be positive")
        if not 0 < guest_share <= 1:
            raise ValueError("guest_share must be in (0, 1]")
        self.budget = budget
        self.window = window
        self.guest_cap = int(budget * guest_share)
        self._window_start = None
        self._account_used = 0
        self._guest_used = {}
        self.audit = []

    def _roll(self, now):
        if self._window_start is None:
            self._window_start = now
            return
        if now < self._window_start:
            raise ValueError("time moved backwards")
        if now - self._window_start >= self.window:
            # Skip whole elapsed windows; stale usage never carries over.
            elapsed = int((now - self._window_start) // self.window)
            self._window_start += elapsed * self.window
            self._account_used = 0
            self._guest_used = {}

    def admit(self, account, guest, grant_id, amount, now):
        """Burn `amount` for `guest` under `grant_id` against `account`.

        Returns (True, "admitted") or (False, reason). Refusals record
        nothing: no partial burn, no audit entry for usage that did
        not happen.
        """
        if not account or not guest or not grant_id:
            return False, "account, guest and grant_id are required"
        if not isinstance(amount, int) or amount <= 0:
            return False, "amount must be a positive integer"
        self._roll(now)
        if amount > self.guest_cap:
            return False, "single burn exceeds guest cap"
        if self._guest_used.get(guest, 0) + amount > self.guest_cap:
            return False, "guest cap exhausted for window"
        if self._account_used + amount > self.budget:
            return False, "account budget exhausted for window"
        self._account_used += amount
        self._guest_used[guest] = self._guest_used.get(guest, 0) + amount
        self.audit.append(
            {
                "account": account,
                "guest": guest,
                "grant_id": grant_id,
                "amount": amount,
                "at": now,
                "window_start": self._window_start,
            }
        )
        return True, "admitted"

    def remaining(self, now):
        self._roll(now)
        return self.budget - self._account_used

    def guest_remaining(self, guest, now):
        self._roll(now)
        return self.guest_cap - self._guest_used.get(guest, 0)


def _self_check():
    led = QuotaLedger(budget=100, window=60)
    ok, _ = led.admit("acct", "guest-a", "grant-1", 50, now=1000)
    assert ok and led.remaining(1000) == 50
    ok, why = led.admit("acct", "guest-a", "grant-1", 1, now=1001)
    assert not ok and "guest cap" in why
    ok, _ = led.admit("acct", "guest-b", "grant-2", 50, now=1002)
    assert ok and led.remaining(1002) == 0
    assert led.remaining(1000 + 60) == 100  # window reset, no leak
    print("guest_burn_quota self-check ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
