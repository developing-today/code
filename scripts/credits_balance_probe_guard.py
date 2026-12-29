#!/usr/bin/env python3
"""Guard core for #16913: AI-credits balance probe honesty.

The Antigravity ACP door refused generation because the account's AI
credits balance was too low, while the run still recorded success. The
earlier slice classified that refusal; this core judges the balance
probe itself: the reading must be known, fresh, and taken on the same
account the door draws on, a low or empty balance must carry a named
owner action that has not expired, and generation claims must agree
with the balance.
"""

from __future__ import annotations


def evaluate(probe, now, max_age_s=86400, low_threshold=10):
    findings = []
    balance = probe.get("balance")
    checked_at = probe.get("checked_at")
    if balance is None:
        findings.append({"code": "balance-unknown"})
    if checked_at is None or now - checked_at > max_age_s:
        findings.append({"code": "balance-stale"})
    account = probe.get("account")
    door_account = probe.get("door_account")
    if account and door_account and account != door_account:
        findings.append(
            {
                "code": "probe-account-mismatch",
                "account": account,
                "door_account": door_account,
            }
        )
    owner_action = probe.get("owner_action")
    expires_at = probe.get("owner_action_expires_at")
    if owner_action and expires_at is not None and expires_at < now:
        findings.append({"code": "owner-action-expired"})
    if balance is not None:
        if balance <= 0 and probe.get("generation_ok"):
            findings.append({"code": "generation-claimed-without-credits"})
        if balance <= 0 and not owner_action:
            findings.append({"code": "empty-balance-no-owner-action"})
        elif 0 < balance <= low_threshold and not owner_action:
            findings.append({"code": "low-balance-no-owner-action"})
        if balance > low_threshold and probe.get("generation_ok") is False:
            findings.append({"code": "generation-failing-despite-balance"})
    return findings


def _self_check():
    good = {
        "account": "a",
        "door_account": "a",
        "balance": 500,
        "checked_at": 1000,
        "generation_ok": True,
    }
    assert evaluate(good, now=2000) == []
    empty = {
        "account": "a",
        "door_account": "a",
        "balance": 0,
        "checked_at": 1000,
        "generation_ok": True,
    }
    codes = {f["code"] for f in evaluate(empty, now=2000)}
    assert codes == {
        "generation-claimed-without-credits",
        "empty-balance-no-owner-action",
    }, codes
    print("credits_balance_probe_guard self-check PASS")


if __name__ == "__main__":
    _self_check()
