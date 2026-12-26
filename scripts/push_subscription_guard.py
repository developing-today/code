#!/usr/bin/env python3
"""PM push-subscription darkness guard (#14048).

Web Push delivery was dark for a week: the subscription table was
empty after the last endpoint returned `gone`, sends stopped, and
nothing noticed until an unrelated re-proof. This pure core pins the
detection contract: zero subscriptions while undelivered incidents
exist is a dark-delivery finding; a sends ledger silent past the
bound while incidents wait is the same finding even if a stale
subscription row remains; `gone` outcomes prune the endpoint and, if
it was the last one, raise the finding immediately.
"""

SILENCE_BOUND_DAYS = 7


def judge(subscriptions, undelivered_incidents, days_since_send):
    """Returns (outcome, finding): "ok" or "dark"."""
    if subscriptions < 0 or undelivered_incidents < 0:
        return "dark", "negative counts are malformed readings"
    if undelivered_incidents == 0:
        return "ok", ""
    if subscriptions == 0:
        return "dark", (
            "zero push subscriptions with %d undelivered incidents; "
            "no alert can reach a phone" % undelivered_incidents
        )
    if days_since_send is None or days_since_send > SILENCE_BOUND_DAYS:
        return "dark", (
            "sends ledger silent %r days with %d undelivered "
            "incidents" % (days_since_send, undelivered_incidents)
        )
    return "ok", ""


def after_send_outcome(outcome, subscriptions_before):
    """Apply a send outcome to the subscription count.

    `gone` prunes one endpoint; returns (remaining, finding).
    """
    if outcome == "gone":
        remaining = max(0, subscriptions_before - 1)
        if remaining == 0:
            return remaining, (
                "last push endpoint gone; delivery is dark until a device re-registers"
            )
        return remaining, ""
    if outcome == "sent":
        return subscriptions_before, ""
    return subscriptions_before, "unknown send outcome %r" % (outcome,)


def _self_check():
    assert judge(0, 3, 9)[0] == "dark"
    assert judge(0, 0, 9)[0] == "ok"
    assert judge(1, 2, 8)[0] == "dark"
    assert judge(1, 2, 1)[0] == "ok"
    assert after_send_outcome("gone", 1)[0] == 0
    assert after_send_outcome("gone", 1)[1]
    print("push_subscription_guard self-check ok")


if __name__ == "__main__":
    _self_check()
