#!/usr/bin/env python3
"""Kubernetes HPA autoscaling/v2 anti-thrashing linter (#26510).

Static validator (stdlib only; caller parses YAML/JSON into dicts) for
HorizontalPodAutoscalers fronting cache-warm services, where a fast
scale-down throws away warm caches and the next spike pays for it:

- ``autoscaling/v2`` with a ``scaleTargetRef``, ``1 <= minReplicas <
  maxReplicas`` and at least one metric -- an HPA with no metric or a
  pinned replica count is decoration.
- Asymmetric behaviour: ``scaleDown.stabilizationWindowSeconds`` at
  least 300 for cache-warm services (the v2 default is already 300;
  explicitly lowering it is the thrash), and the scale-up window no
  longer than the scale-down window.
- Capped scale-down: ``scaleDown.policies`` must be present, each
  policy period at least 60s, and a Percent policy may remove at most
  half the replicas per period.  ``selectPolicy: Disabled`` on
  scale-down is reported -- it silently pins the fleet at its peak.

Source supplement: research-supplement-k8s-hpa-v2-behavior-21513-b240-v1
Refs #21513, #18437, #20785.
"""

from __future__ import annotations

import sys
from dataclasses import dataclass

MIN_SCALE_DOWN_WINDOW = 300
MIN_POLICY_PERIOD = 60
MAX_SCALE_DOWN_PERCENT = 50


@dataclass(frozen=True)
class Finding:
    severity: str  # "error" | "warning"
    code: str
    message: str


def _window(behavior: dict, direction: str) -> int | None:
    section = behavior.get(direction) or {}
    value = section.get("stabilizationWindowSeconds")
    return value if isinstance(value, int) else None


def validate(hpa: dict, cache_warm: bool = True) -> list[Finding]:
    findings: list[Finding] = []
    if not isinstance(hpa, dict):
        return [Finding("error", "not-a-mapping", "HPA must be a mapping")]
    if hpa.get("apiVersion") != "autoscaling/v2":
        findings.append(
            Finding(
                "error",
                "api-version",
                "apiVersion must be autoscaling/v2; v1 has no behaviour "
                "controls to lint",
            )
        )
    if hpa.get("kind") != "HorizontalPodAutoscaler":
        findings.append(
            Finding("error", "kind", "kind must be HorizontalPodAutoscaler")
        )
    spec = hpa.get("spec") or {}
    if not spec.get("scaleTargetRef"):
        findings.append(Finding("error", "no-target", "spec.scaleTargetRef is missing"))
    min_replicas = spec.get("minReplicas", 1)
    max_replicas = spec.get("maxReplicas")
    if not isinstance(max_replicas, int) or max_replicas < 1:
        findings.append(
            Finding(
                "error", "max-replicas", "spec.maxReplicas must be a positive integer"
            )
        )
    elif not isinstance(min_replicas, int) or min_replicas < 1:
        findings.append(
            Finding("error", "min-replicas", "spec.minReplicas must be at least 1")
        )
    elif min_replicas >= max_replicas:
        findings.append(
            Finding(
                "error",
                "pinned-replicas",
                f"minReplicas {min_replicas} >= maxReplicas "
                f"{max_replicas}; the HPA can never scale",
            )
        )
    if not spec.get("metrics"):
        findings.append(
            Finding(
                "error",
                "no-metrics",
                "spec.metrics is empty; the HPA has nothing to react to",
            )
        )
    behavior = spec.get("behavior") or {}
    down_window = _window(behavior, "scaleDown")
    up_window = _window(behavior, "scaleUp")
    if cache_warm:
        if down_window is None:
            findings.append(
                Finding(
                    "warning",
                    "scale-down-window-implicit",
                    "scaleDown.stabilizationWindowSeconds is implicit; "
                    "state the >=300s window so a later edit cannot "
                    "quietly lower it",
                )
            )
        elif down_window < MIN_SCALE_DOWN_WINDOW:
            findings.append(
                Finding(
                    "error",
                    "scale-down-window-too-short",
                    f"scaleDown window {down_window}s < "
                    f"{MIN_SCALE_DOWN_WINDOW}s thrashes warm caches",
                )
            )
    if down_window is not None and up_window is not None and up_window > down_window:
        findings.append(
            Finding(
                "error",
                "asymmetry-inverted",
                f"scaleUp window {up_window}s exceeds scaleDown window "
                f"{down_window}s; scale up fast, down slow",
            )
        )
    scale_down = behavior.get("scaleDown") or {}
    if scale_down.get("selectPolicy") == "Disabled":
        findings.append(
            Finding(
                "warning",
                "scale-down-disabled",
                "scaleDown selectPolicy Disabled pins the fleet at peak",
            )
        )
    policies = scale_down.get("policies")
    if cache_warm and not policies:
        findings.append(
            Finding(
                "error",
                "scale-down-uncapped",
                "cache-warm HPA needs capped scaleDown.policies",
            )
        )
    for policy in policies or []:
        if not isinstance(policy, dict):
            findings.append(
                Finding(
                    "error",
                    "policy-not-a-mapping",
                    f"scaleDown policy {policy!r} is not a mapping",
                )
            )
            continue
        period = policy.get("periodSeconds")
        if not isinstance(period, int) or period < MIN_POLICY_PERIOD:
            findings.append(
                Finding(
                    "error",
                    "policy-period-too-short",
                    f"scaleDown policy periodSeconds {period!r} < {MIN_POLICY_PERIOD}",
                )
            )
        if policy.get("type") == "Percent":
            value = policy.get("value")
            if (
                not isinstance(value, int)
                or value > MAX_SCALE_DOWN_PERCENT
                or value < 1
            ):
                findings.append(
                    Finding(
                        "error",
                        "policy-percent-uncapped",
                        f"scaleDown Percent value {value!r} must be "
                        f"1..{MAX_SCALE_DOWN_PERCENT} per period",
                    )
                )
    return findings


def errors(findings: list[Finding]) -> list[Finding]:
    return [f for f in findings if f.severity == "error"]


def main(argv: list[str]) -> int:
    print("k8s-hpa-antithrash-lint: import validate; see module docstring (#26510)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
