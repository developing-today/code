#!/usr/bin/env python3
"""Kubernetes Job podReplacementPolicy audit (#26996).

By default a Job controller creates a replacement Pod as soon as the
old Pod starts terminating (podReplacementPolicy: TerminatingOrFailed).
Under a tight ResourceQuota or a Kueue queue that double-counts quota:
the replacement can be rejected (or starve siblings) while the
terminating Pod still holds its allocation. Quota-sensitive and GPU
batch Jobs should set spec.podReplacementPolicy: Failed so replacements
wait for graceful termination to finish.
"""

import sys

VALID_POLICIES = ("Failed", "TerminatingOrFailed")


def _containers(job):
    template = (job.get("spec") or {}).get("template") or {}
    pod_spec = template.get("spec") or {}
    return (pod_spec.get("containers") or []) + (pod_spec.get("initContainers") or [])


def _requests_gpu(job):
    for container in _containers(job):
        resources = container.get("resources") or {}
        for section in ("limits", "requests"):
            for name in resources.get(section) or {}:
                if name.endswith("/gpu") or name == "gpu":
                    return True
    return False


def _kueue_managed(job):
    metadata = job.get("metadata") or {}
    labels = metadata.get("labels") or {}
    annotations = metadata.get("annotations") or {}
    return any(k.startswith("kueue.x-k8s.io/") for k in labels) or any(
        k.startswith("kueue.x-k8s.io/") for k in annotations
    )


def audit_job(job, *, quota_sensitive=False):
    """Return findings for one batch/v1 Job manifest (as a dict)."""
    findings = []
    if job.get("kind") != "Job":
        return [f"kind is {job.get('kind')!r}, not Job"]
    spec = job.get("spec") or {}
    policy = spec.get("podReplacementPolicy")
    if policy is not None and policy not in VALID_POLICIES:
        findings.append(
            f"podReplacementPolicy {policy!r} is invalid: "
            f"expected one of {VALID_POLICIES}"
        )
        return findings
    sensitive = quota_sensitive or _requests_gpu(job) or _kueue_managed(job)
    if sensitive and policy != "Failed":
        reasons = []
        if _requests_gpu(job):
            reasons.append("requests GPU")
        if _kueue_managed(job):
            reasons.append("Kueue-managed")
        if quota_sensitive:
            reasons.append("declared quota-sensitive")
        findings.append(
            "quota-sensitive Job (" + ", ".join(reasons) + ") must set "
            "spec.podReplacementPolicy: Failed so replacement Pods wait "
            "for termination instead of double-consuming quota; got "
            + (repr(policy) if policy else "unset (TerminatingOrFailed)")
        )
    if (
        policy == "Failed"
        and spec.get("completionMode") == "Indexed"
        and (spec.get("parallelism") or 1) == 1
    ):
        findings.append(
            "Indexed Job with parallelism 1 gains nothing from "
            "podReplacementPolicy: Failed; drop it or raise parallelism"
        )
    return findings


def audit_jobs(jobs, *, quota_sensitive_names=()):
    findings = []
    for job in jobs:
        name = (job.get("metadata") or {}).get("name", "<unnamed>")
        for finding in audit_job(job, quota_sensitive=name in quota_sensitive_names):
            findings.append(f"{name}: {finding}")
    return findings


def _job(policy=None, gpu=False, kueue=False):
    container = {"name": "main", "resources": {}}
    if gpu:
        container["resources"] = {"limits": {"nvidia.com/gpu": 1}}
    job = {
        "kind": "Job",
        "metadata": {"name": "train"},
        "spec": {"template": {"spec": {"containers": [container]}}},
    }
    if policy:
        job["spec"]["podReplacementPolicy"] = policy
    if kueue:
        job["metadata"]["labels"] = {"kueue.x-k8s.io/queue-name": "batch"}
    return job


def main():
    assert audit_job(_job(policy="Failed", gpu=True)) == []
    assert audit_job(_job(gpu=True))
    assert audit_job(_job()) == []
    print("k8s_pod_replacement_policy: self-check ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
