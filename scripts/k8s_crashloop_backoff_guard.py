#!/usr/bin/env python3
"""Guard kubelet CrashLoopBackOff tuning, KEP-4603/5593 (#26902).

Lowering crashLoopBackOff.maxContainerRestartPeriod speeds recovery
for fast workloads but multiplies kubelet/API restart churn when a
whole node or deployment is broken.  A reference profile therefore
needs a bounded ceiling (never below the initial backoff, never so
low it becomes a restart storm), an alert threshold on restart rate,
and an explicit carve-out: only labelled fast-recovery workloads get
the tight ceiling.
"""

import sys

DEFAULT_CEILING_S = 300
MIN_CEILING_S = 10
MAX_CEILING_S = 3600


def audit(profile):
    f = []
    ceiling = profile.get("max_container_restart_period_s")
    if ceiling is None:
        f.append("WARN: no maxContainerRestartPeriod set; kubelet default 300s applies")
        ceiling = DEFAULT_CEILING_S
    if not isinstance(ceiling, (int, float)) or ceiling <= 0:
        f.append(f"ERROR: maxContainerRestartPeriod {ceiling!r} not positive")
        ceiling = DEFAULT_CEILING_S
    if ceiling < MIN_CEILING_S:
        f.append(
            f"ERROR: ceiling {ceiling}s below {MIN_CEILING_S}s floor: restart-storm risk"
        )
    if ceiling > MAX_CEILING_S:
        f.append(
            f"ERROR: ceiling {ceiling}s above {MAX_CEILING_S}s: recovery effectively unbounded"
        )
    initial = profile.get("initial_backoff_s", 10)
    if ceiling < initial:
        f.append(f"ERROR: ceiling {ceiling}s below initial backoff {initial}s")
    if ceiling < DEFAULT_CEILING_S and not profile.get("fast_recovery_label_selector"):
        f.append(
            "ERROR: tightened ceiling without fast-recovery label selector scoping"
        )
    if ceiling < DEFAULT_CEILING_S and not profile.get("restart_rate_alert_per_min"):
        f.append("ERROR: tightened ceiling without restart-rate alert threshold")
    alert = profile.get("restart_rate_alert_per_min")
    if alert is not None and alert <= 0:
        f.append("ERROR: restart-rate alert threshold not positive")
    if profile.get("restart_policy") == "Never" and profile.get(
        "expects_crashloop_recovery"
    ):
        f.append("ERROR: restartPolicy=Never never enters CrashLoopBackOff recovery")
    if profile.get("node_wide") and ceiling < 60:
        f.append(
            "WARN: node-wide ceiling under 60s applies to every workload on the node"
        )
    return f


def _self_check():
    good = {
        "max_container_restart_period_s": 60,
        "initial_backoff_s": 10,
        "fast_recovery_label_selector": "recovery=fast",
        "restart_rate_alert_per_min": 20,
        "restart_policy": "Always",
    }
    assert audit(good) == [], audit(good)
    assert any(
        "storm" in x for x in audit({**good, "max_container_restart_period_s": 5})
    )
    print("k8s_crashloop_backoff_guard self-check ok")


if __name__ == "__main__":
    if "--self-check" in sys.argv:
        _self_check()
    else:
        print(__doc__)
