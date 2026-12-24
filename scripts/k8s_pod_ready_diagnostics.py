#!/usr/bin/env python3
"""Controller health diagnostics via PodReadyToStartContainers (#27005).

PodReadyToStartContainers turns true once the pod sandbox exists and
the kubelet can start containers.  Inspecting it separately from
Initialized separates CNI/sandbox stalls (scheduled, but never ready
to start containers) from init-container failures (ready to start,
never Initialized) and from image-pull/container startup failures
(Initialized, never ContainersReady) -- three different owners that a
single "not ready" bucket conflates.

Pods on older kubelets may lack the condition entirely; that is
reported as unknown with an Initialized-based fallback, never as a
sandbox stall.
"""

from __future__ import annotations

CATEGORIES = (
    "ready",
    "unscheduled",
    "sandbox-stall",
    "init-container",
    "container-startup",
    "unknown-no-condition",
    "failed",
    "succeeded",
)


def _conditions(pod: dict) -> dict[str, str]:
    result = {}
    for condition in (pod.get("status") or {}).get("conditions") or []:
        result[condition.get("type", "")] = condition.get("status", "")
    return result


def _waiting_reasons(pod: dict) -> list[str]:
    reasons = []
    status = pod.get("status") or {}
    for key in ("initContainerStatuses", "containerStatuses"):
        for entry in status.get(key) or []:
            waiting = (entry.get("state") or {}).get("waiting") or {}
            if waiting.get("reason"):
                reasons.append(waiting["reason"])
    return reasons


def diagnose_pod(pod: dict) -> dict:
    """Classify one pod's startup health from its conditions."""
    status = pod.get("status") or {}
    phase = status.get("phase", "")
    conditions = _conditions(pod)
    reasons = _waiting_reasons(pod)

    def result(category: str, detail: str) -> dict:
        return {
            "category": category,
            "detail": detail,
            "phase": phase,
            "conditions": conditions,
            "waiting_reasons": reasons,
        }

    if phase == "Succeeded":
        return result("succeeded", "pod completed successfully")
    if phase == "Failed":
        return result("failed", "pod phase is Failed")
    if conditions.get("Ready") == "True":
        return result("ready", "Ready condition is True")
    if conditions.get("PodScheduled") != "True":
        return result(
            "unscheduled", "PodScheduled is not True; scheduler-side"
        )

    ready_to_start = conditions.get("PodReadyToStartContainers")
    if ready_to_start is None:
        return result(
            "unknown-no-condition",
            "PodReadyToStartContainers absent (older kubelet); "
            "falling back to Initialized="
            + conditions.get("Initialized", "absent"),
        )
    if ready_to_start != "True":
        return result(
            "sandbox-stall",
            "scheduled but PodReadyToStartContainers is not True; "
            "CNI/sandbox setup has not completed",
        )
    if conditions.get("Initialized") != "True":
        return result(
            "init-container",
            "ready to start containers but Initialized is not True; "
            "init containers have not completed"
            + (f" ({', '.join(reasons)})" if reasons else ""),
        )
    if conditions.get("ContainersReady") != "True":
        return result(
            "container-startup",
            "Initialized but ContainersReady is not True; image pull "
            "or container startup is failing"
            + (f" ({', '.join(reasons)})" if reasons else ""),
        )
    return result(
        "container-startup",
        "containers ready but Ready is not True; readiness probes "
        "are failing",
    )


def summarize_rollout(pods: list[dict]) -> dict:
    """Count pods per diagnostic category for rollout output."""
    counts = {category: 0 for category in CATEGORIES}
    for pod in pods:
        counts[diagnose_pod(pod)["category"]] += 1
    counts["total"] = len(pods)
    counts["stalled"] = (
        counts["sandbox-stall"]
        + counts["init-container"]
        + counts["container-startup"]
    )
    return counts


def main() -> int:
    print("k8s-pod-ready-diagnostics ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
