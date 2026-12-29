#!/usr/bin/env python3
"""Broker-stack perf: queue-read and fleet-gh overhead measured against direct baseline with medians; DERP vs direct tailnet path named; hot-path budget declared and regression flagged; refreshing-broker hang has prompt fallback; cold-refresh cost bounded/parallelised; measurements carry load context, stale numbers never presented fresh. (#13894)."""


def evaluate(s):
    f = []
    if not s.get("queue_read_median_measured"):
        f.append("queue-read-unmeasured")
    if not s.get("fleet_gh_overhead_vs_direct_measured"):
        f.append("gh-overhead-unmeasured")
    if not s.get("tailnet_path_named"):
        f.append("tailnet-path-unnamed")
    if not s.get("hot_path_budget_declared"):
        f.append("no-perf-budget")
    if not s.get("regression_flagged"):
        f.append("perf-regression-unflagged")
    if not s.get("refresh_hang_fallback"):
        f.append("refresh-hang-no-fallback")
    if not s.get("load_context_recorded"):
        f.append("measurements-without-load-context")
    if s.get("stale_numbers_presented_fresh"):
        f.append("stale-perf-presented-fresh")
    return f


OK = {
    "queue_read_median_measured": True,
    "fleet_gh_overhead_vs_direct_measured": True,
    "tailnet_path_named": True,
    "hot_path_budget_declared": True,
    "regression_flagged": True,
    "refresh_hang_fallback": True,
    "load_context_recorded": True,
    "stale_numbers_presented_fresh": False,
}


def _self_check():
    assert evaluate(OK) == []
    assert "queue-read-unmeasured" in evaluate(
        dict(OK, queue_read_median_measured=False)
    )
    print("broker_stack_perf_budget_guard self-check OK")


if __name__ == "__main__":
    _self_check()
