#!/usr/bin/env python3
"""Kubernetes Job podFailurePolicy / DisruptionTarget lint (#27214).

Infrastructure disruptions (preemption, taint-manager deletion,
eviction, PodGC, kubelet termination) are not application failures.
A batch/v1 Job template must therefore:

* pair ``onPodConditions: [{type: DisruptionTarget}]`` with
  ``action: Ignore`` in ``spec.podFailurePolicy.rules`` so a
  disruption does not consume the Job's retry budget; and
* carry disruption-reason telemetry covering every known reason, so
  drains are visible without paging as application faults.

``validate_job`` checks the manifest; ``validate_alerting`` checks the
telemetry/alert configuration that accompanies it.
"""

from __future__ import annotations

import sys

DISRUPTION_REASONS = {
    "PreemptionByScheduler",
    "DeletionByTaintManager",
    "EvictionByEvictionAPI",
    "DeletionByPodGC",
    "TerminationByKubelet",
}

VALID_ACTIONS = {"FailJob", "Ignore", "Count"}


def recommended_rule():
    """The canonical DisruptionTarget podFailurePolicy rule."""
    return {
        "action": "Ignore",
        "onPodConditions": [{"type": "DisruptionTarget"}],
    }


def _name(manifest):
    metadata = manifest.get("metadata") if isinstance(manifest, dict) else None
    if isinstance(metadata, dict):
        return metadata.get("name") or "<unnamed>"
    return "<unnamed>"


def validate_job(manifest):
    """Return findings for one batch/v1 Job manifest."""
    findings = []
    if not isinstance(manifest, dict) or manifest.get("kind") != "Job":
        return ["manifest kind must be 'Job'"]
    if manifest.get("apiVersion") != "batch/v1":
        findings.append(
            "Job {!r} apiVersion {!r} must be batch/v1".format(
                _name(manifest), manifest.get("apiVersion")
            )
        )
    spec = manifest.get("spec")
    if not isinstance(spec, dict):
        return findings + ["Job {!r} spec must be a mapping".format(_name(manifest))]
    policy = spec.get("podFailurePolicy")
    rules = policy.get("rules") if isinstance(policy, dict) else None
    if not isinstance(rules, list) or not rules:
        findings.append(
            "Job {!r} has no spec.podFailurePolicy.rules; disruptions "
            "will consume its retry budget".format(_name(manifest))
        )
        return findings
    disruption_actions = []
    for rule in rules:
        if not isinstance(rule, dict):
            findings.append(
                "Job {!r} podFailurePolicy rule must be a mapping".format(
                    _name(manifest)
                )
            )
            continue
        action = rule.get("action")
        if action not in VALID_ACTIONS:
            findings.append(
                "Job {!r} podFailurePolicy action {!r} is not one of {}".format(
                    _name(manifest), action, sorted(VALID_ACTIONS)
                )
            )
        conditions = rule.get("onPodConditions") or []
        if isinstance(conditions, list) and any(
            isinstance(c, dict) and c.get("type") == "DisruptionTarget"
            for c in conditions
        ):
            disruption_actions.append(action)
    if not disruption_actions:
        findings.append(
            "Job {!r} podFailurePolicy has no DisruptionTarget rule; add {}".format(
                _name(manifest), recommended_rule()
            )
        )
    elif disruption_actions != ["Ignore"]:
        findings.append(
            "Job {!r} DisruptionTarget action(s) {} must be exactly "
            "['Ignore'] so infrastructure drains do not count as "
            "application failures".format(_name(manifest), disruption_actions)
        )
    return findings


def validate_alerting(config):
    """Validate disruption telemetry/alert configuration for a Job.

    Expected shape::

        {"reasons": [...], "page_on_disruption": bool,
         "counts_toward_retry_budget": bool, "metric": "name"}
    """
    findings = []
    if not isinstance(config, dict):
        return ["alerting config must be a mapping"]
    reasons = config.get("reasons")
    if not isinstance(reasons, (list, set, tuple)):
        findings.append("alerting config must list disruption reasons")
    else:
        missing = DISRUPTION_REASONS - set(reasons)
        if missing:
            findings.append(
                "disruption telemetry misses reason(s) {}; drains "
                "with those reasons would be invisible".format(sorted(missing))
            )
        unknown = set(reasons) - DISRUPTION_REASONS
        if unknown:
            findings.append(
                "disruption telemetry names unknown reason(s) {}".format(
                    sorted(unknown)
                )
            )
    if config.get("page_on_disruption"):
        findings.append(
            "disruptions must not page as application faults; route "
            "them to telemetry/dashboards instead"
        )
    if config.get("counts_toward_retry_budget"):
        findings.append("disruptions must not consume the Job retry budget")
    if not (config.get("metric") or "").strip():
        findings.append("disruption telemetry must name the metric it emits")
    return findings


def _self_check():
    job = {
        "apiVersion": "batch/v1",
        "kind": "Job",
        "metadata": {"name": "nightly"},
        "spec": {"podFailurePolicy": {"rules": [recommended_rule()]}},
    }
    assert validate_job(job) == []
    assert (
        validate_alerting(
            {
                "reasons": sorted(DISRUPTION_REASONS),
                "page_on_disruption": False,
                "counts_toward_retry_budget": False,
                "metric": "job_pod_disruptions_total",
            }
        )
        == []
    )
    print("k8s_job_disruption_policy self-check ok")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
