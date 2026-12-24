#!/usr/bin/env python3
"""Reserve burn-rate guard (#8925).

The alternate final reserve burned +16pp of weekly quota in about
an hour, unattributed. Earlier slices guarded attribution; this
guard names the rate side: burn rate over its bound (or unknown),
unattributed share over its bound, reserve low with no alert fired,
material burn with no consumer named, and a burn reading presented
as fresh when it is stale.
"""

MAX_BURN_PP_PER_HOUR = 4
MAX_UNATTRIBUTED_SHARE = 0.25
LOW_RESERVE_PP = 10
MAX_READING_AGE_MINUTES = 30


def evaluate(snap):
    findings = []
    rate = snap.get("burn_pp_per_hour")
    if rate is None:
        findings.append("burn-rate-unknown")
    elif rate > (snap.get("max_burn_pp_per_hour") or MAX_BURN_PP_PER_HOUR):
        findings.append("burn-rate-over-bound")
    share = snap.get("unattributed_share")
    if share is not None and share > (
        snap.get("max_unattributed_share") or MAX_UNATTRIBUTED_SHARE
    ):
        findings.append("unattributed-share-over-bound")
    remaining = snap.get("reserve_remaining_pp")
    if (
        remaining is not None
        and remaining < LOW_RESERVE_PP
        and not snap.get("alert_fired")
    ):
        findings.append("reserve-low-no-alert")
    if rate and rate > 1 and not snap.get("consumer_named"):
        findings.append("material-burn-no-consumer")
    age = snap.get("reading_age_minutes")
    if (
        age is not None
        and age > MAX_READING_AGE_MINUTES
        and snap.get("presented_as_fresh")
    ):
        findings.append("stale-reading-as-fresh")
    return findings


def _self_check():
    ok = {
        "burn_pp_per_hour": 1.5,
        "unattributed_share": 0.1,
        "reserve_remaining_pp": 40,
        "consumer_named": True,
        "reading_age_minutes": 5,
        "presented_as_fresh": True,
    }
    assert evaluate(ok) == []
    assert "burn-rate-over-bound" in evaluate(dict(ok, burn_pp_per_hour=16))
    print("reserve_burn_rate_guard self-check OK")


if __name__ == "__main__":
    _self_check()
