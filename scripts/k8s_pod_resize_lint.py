#!/usr/bin/env python3
"""Lint core for #25688: Kubernetes in-place pod resize policy & RBAC.

Workloads adopting resizePolicy must declare it per resource with a
valid restart policy, back it with requests/limits, and grant the
pods/resize subresource least-privilege. Pending/in-progress resize
conditions must surface instead of stalling silently.
"""

from __future__ import annotations

RESOURCES = {"cpu", "memory"}
RESTART_POLICIES = {"NotRequired", "RestartContainer"}
RESIZE_VERBS = {"update", "patch", "get"}


def evaluate(workload):
    findings = []
    for container in workload.get("containers", []):
        name = container.get("name")
        resources = container.get("resources") or {}
        requests = resources.get("requests") or {}
        limits = resources.get("limits") or {}
        seen = set()
        for policy in container.get("resizePolicy") or []:
            resource = policy.get("resourceName")
            restart = policy.get("restartPolicy")
            if resource not in RESOURCES:
                findings.append(
                    {
                        "code": "resize-unknown-resource",
                        "container": name,
                        "resource": resource,
                    }
                )
                continue
            if resource in seen:
                findings.append(
                    {
                        "code": "resize-duplicate-resource",
                        "container": name,
                        "resource": resource,
                    }
                )
            seen.add(resource)
            if restart not in RESTART_POLICIES:
                findings.append(
                    {
                        "code": "resize-bad-restart-policy",
                        "container": name,
                        "resource": resource,
                    }
                )
            if resource not in requests and resource not in limits:
                findings.append(
                    {
                        "code": "resize-without-resources",
                        "container": name,
                        "resource": resource,
                    }
                )
            # Guaranteed QoS (request == limit) plus a no-restart resize
            # silently changes the pod's QoS class; require an explicit ack.
            if (
                restart == "NotRequired"
                and resource in requests
                and requests.get(resource) == limits.get(resource)
                and not container.get("resizeQosAck")
            ):
                findings.append(
                    {
                        "code": "resize-qos-change-unacked",
                        "container": name,
                        "resource": resource,
                    }
                )
    for rule in workload.get("rbac", []):
        resources = rule.get("resources") or []
        if "pods/resize" not in resources and "*" not in resources:
            continue
        verbs = set(rule.get("verbs") or [])
        if "*" in verbs or verbs - RESIZE_VERBS:
            findings.append(
                {"code": "resize-rbac-overbroad-verbs", "verbs": sorted(verbs)}
            )
        if "*" in resources:
            findings.append({"code": "resize-rbac-wildcard-resource"})
        if not rule.get("resourceNames") and not rule.get("namespaceScoped"):
            findings.append({"code": "resize-rbac-unscoped"})
    for cond in workload.get("conditions", []):
        ctype, status = cond.get("type"), cond.get("status")
        if status != "True":
            continue
        if ctype == "PodResizePending" and cond.get("reason") in (
            "Infeasible",
            "Deferred",
        ):
            if not cond.get("alerted"):
                findings.append(
                    {"code": "resize-pending-unalerted", "reason": cond.get("reason")}
                )
        if ctype == "PodResizeInProgress":
            age = cond.get("ageSeconds")
            if age is None or age > cond.get("maxSeconds", 600):
                findings.append({"code": "resize-in-progress-stuck", "ageSeconds": age})
    return findings


def _self_check():
    ok = {
        "containers": [
            {
                "name": "app",
                "resources": {"requests": {"cpu": "500m"}, "limits": {"cpu": "1"}},
                "resizePolicy": [
                    {"resourceName": "cpu", "restartPolicy": "NotRequired"}
                ],
            }
        ],
        "rbac": [
            {
                "verbs": ["update"],
                "resources": ["pods/resize"],
                "resourceNames": ["app-0"],
            }
        ],
    }
    assert evaluate(ok) == []
    bad = {
        "containers": [
            {
                "name": "app",
                "resizePolicy": [{"resourceName": "gpu", "restartPolicy": "Sometimes"}],
            }
        ],
        "rbac": [{"verbs": ["*"], "resources": ["*"]}],
    }
    codes = {f["code"] for f in evaluate(bad)}
    assert "resize-unknown-resource" in codes
    assert "resize-rbac-overbroad-verbs" in codes
    print("k8s_pod_resize_lint self-check ok")


if __name__ == "__main__":
    _self_check()
