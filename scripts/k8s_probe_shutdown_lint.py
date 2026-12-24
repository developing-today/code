#!/usr/bin/env python3
"""Kubernetes workload probe + shutdown manifest lint (#27367).

Checks a Pod-spec-shaped dict (already-parsed manifest; this lint does
not parse YAML) for the two lifecycle mistakes that cause restart loops
and dropped requests:

* Slow-boot containers without a ``startupProbe``: liveness probes with
  a large ``initialDelaySeconds`` (or a declared boot time) mean the
  kubelet will kill the container mid-boot or sit blind for minutes.
  A startupProbe whose budget (periodSeconds x failureThreshold) is
  smaller than the declared boot time is the same bug wearing a hat.
* ``preStop`` hooks without termination headroom: the hook runs inside
  ``terminationGracePeriodSeconds``; a sleep that eats the whole grace
  period gets SIGKILLed mid-drain. The grace period must be explicit
  when a preStop hook exists and must leave headroom after the hook.
"""

from __future__ import annotations

import re
import sys

SLOW_BOOT_DELAY_SECONDS = 30
MIN_HEADROOM_SECONDS = 5
DEFAULT_GRACE_SECONDS = 30


def _boot_seconds(container: dict, annotations: dict) -> int | None:
    if isinstance(container.get("bootSeconds"), (int, float)):
        return int(container["bootSeconds"])
    raw = annotations.get("boot-seconds") or annotations.get("example.com/boot-seconds")
    if raw is not None:
        try:
            return int(raw)
        except (TypeError, ValueError):
            return None
    return None


def _prestop_seconds(container: dict) -> int | None:
    """Estimate preStop duration; None when there is no hook."""
    hook = (container.get("lifecycle") or {}).get("preStop") or {}
    if not hook:
        return None
    if isinstance(hook.get("sleep"), dict):
        return int(hook["sleep"].get("seconds", 0))
    command = (hook.get("exec") or {}).get("command") or []
    joined = " ".join(str(c) for c in command)
    m = re.search(r"\bsleep\s+(\d+)", joined)
    if m:
        return int(m.group(1))
    # Unknown exec hook: assume it needs some time, caller checks headroom.
    return 0


def lint_pod_spec(spec: dict, annotations: dict | None = None) -> list[dict]:
    annotations = annotations or {}
    findings: list[dict] = []

    def add(severity: str, rule: str, message: str) -> None:
        findings.append({"severity": severity, "rule": rule, "message": message})

    grace = spec.get("terminationGracePeriodSeconds")
    for container in spec.get("containers") or []:
        name = container.get("name", "<unnamed>")
        boot = _boot_seconds(container, annotations)
        startup = container.get("startupProbe")
        liveness = container.get("livenessProbe") or {}
        delay = liveness.get("initialDelaySeconds", 0) or 0

        slow = (
            boot is not None and boot >= SLOW_BOOT_DELAY_SECONDS
        ) or delay >= SLOW_BOOT_DELAY_SECONDS
        if slow and not startup:
            add(
                "error",
                "startup-probe-required",
                f"container {name!r} boots slowly (boot={boot}s, liveness initialDelay={delay}s) "
                "but has no startupProbe; liveness will kill it mid-boot or wait blind",
            )
        if startup and boot is not None:
            budget = (startup.get("periodSeconds", 10) or 10) * (
                startup.get("failureThreshold", 3) or 3
            )
            if budget < boot:
                add(
                    "error",
                    "startup-probe-budget",
                    f"container {name!r} startupProbe budget {budget}s "
                    f"(period x failureThreshold) is below declared boot time {boot}s",
                )

        prestop = _prestop_seconds(container)
        if prestop is not None:
            if grace is None:
                add(
                    "error",
                    "grace-period-explicit",
                    f"container {name!r} has a preStop hook but terminationGracePeriodSeconds "
                    f"is unset (defaults to {DEFAULT_GRACE_SECONDS}s); set it explicitly so the "
                    "hook budget is reviewed, not inherited",
                )
                effective_grace = DEFAULT_GRACE_SECONDS
            else:
                effective_grace = grace
            if effective_grace <= 0:
                add(
                    "error",
                    "grace-period-positive",
                    f"terminationGracePeriodSeconds={effective_grace} gives the preStop hook "
                    f"of container {name!r} no time at all",
                )
            elif prestop >= effective_grace:
                add(
                    "error",
                    "prestop-exceeds-grace",
                    f"container {name!r} preStop takes ~{prestop}s but grace is "
                    f"{effective_grace}s; it will be SIGKILLed mid-hook",
                )
            elif effective_grace - prestop < MIN_HEADROOM_SECONDS:
                add(
                    "warning",
                    "prestop-headroom",
                    f"container {name!r} preStop (~{prestop}s) leaves only "
                    f"{effective_grace - prestop}s of the {effective_grace}s grace period; "
                    f"leave at least {MIN_HEADROOM_SECONDS}s for the process to exit",
                )
    return findings


def _self_check() -> int:
    good = {
        "terminationGracePeriodSeconds": 60,
        "containers": [
            {
                "name": "api",
                "bootSeconds": 90,
                "startupProbe": {"periodSeconds": 10, "failureThreshold": 12},
                "livenessProbe": {"initialDelaySeconds": 0},
                "lifecycle": {"preStop": {"sleep": {"seconds": 15}}},
            }
        ],
    }
    assert lint_pod_spec(good) == [], lint_pod_spec(good)
    bad = {
        "containers": [
            {
                "name": "api",
                "bootSeconds": 90,
                "livenessProbe": {"initialDelaySeconds": 120},
                "lifecycle": {
                    "preStop": {"exec": {"command": ["sh", "-c", "sleep 45"]}}
                },
            }
        ],
    }
    rules = {f["rule"] for f in lint_pod_spec(bad)}
    assert {
        "startup-probe-required",
        "grace-period-explicit",
        "prestop-exceeds-grace",
    } <= rules, rules
    print("k8s_probe_shutdown_lint self-check ok")
    return 0


def main(argv: list[str]) -> int:
    if not argv:
        return _self_check()
    print(
        "usage: k8s_probe_shutdown_lint.py  (self-check; import lint_pod_spec for manifests)"
    )
    return 2


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
