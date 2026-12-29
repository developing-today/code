#!/usr/bin/env python3
"""Kubernetes topologySpreadConstraints rollout & taint-policy linter
(#26499).

Manifest check (parsed dicts in, findings out; stdlib only) for the
two rollout footguns in the issue:
- A Deployment's topologySpreadConstraints without
  ``matchLabelKeys: [pod-template-hash]`` counts pods from the old
  ReplicaSet during a rollout, so the new ReplicaSet can be blocked
  (DoNotSchedule) or skewed by pods that are about to die.
- On clusters with tainted node pools, ``nodeTaintsPolicy`` must be
  set explicitly: the default (Ignore) computes skew over tainted
  domains the pods cannot actually land in. ``Honor`` is the policy
  that matches schedulable reality there.

Plus the structural rules the API server enforces or silently
ignores (minDomains only bites with DoNotSchedule, matchLabelKeys
must not overlap labelSelector keys, selector must match the pod
template or the spread counts nothing).

Source supplement: research-supplement-k8s-topology-spread-constraints-21513-b238-v1
Refs #21513, #18437, #20785.
"""

from __future__ import annotations

import json
import sys
from dataclasses import dataclass

WORKLOAD_KINDS = frozenset({"Deployment", "StatefulSet", "ReplicaSet"})
TAINT_POLICIES = frozenset({"Honor", "Ignore"})
AFFINITY_POLICIES = frozenset({"Honor", "Ignore"})
UNSATISFIABLE = frozenset({"DoNotSchedule", "ScheduleAnyway"})
ROLLOUT_MATCH_KEY = "pod-template-hash"


@dataclass(frozen=True)
class Finding:
    severity: str  # "error" | "warning"
    code: str
    message: str


def _pod_spec(manifest: dict) -> dict:
    return ((manifest.get("spec") or {}).get("template") or {}).get("spec") or {}


def _template_labels(manifest: dict) -> dict:
    return (
        ((manifest.get("spec") or {}).get("template") or {}).get("metadata") or {}
    ).get("labels") or {}


def _check_constraint(
    kind: str,
    name: str,
    constraint: dict,
    template_labels: dict,
    tainted_pools: bool,
    findings: list[Finding],
) -> None:
    where = f"{kind}/{name}"
    if not isinstance(constraint, dict):
        findings.append(
            Finding(
                "error",
                "constraint-not-a-mapping",
                f"{where}: constraint is not a mapping",
            )
        )
        return
    if not constraint.get("topologyKey"):
        findings.append(
            Finding(
                "error",
                "missing-topology-key",
                f"{where}: topologySpreadConstraint without topologyKey",
            )
        )
    max_skew = constraint.get("maxSkew")
    if isinstance(max_skew, bool) or not isinstance(max_skew, int) or max_skew <= 0:
        findings.append(
            Finding(
                "error",
                "bad-max-skew",
                f"{where}: maxSkew must be a positive integer, got {max_skew!r}",
            )
        )
    when = constraint.get("whenUnsatisfiable")
    if when not in UNSATISFIABLE:
        findings.append(
            Finding(
                "error",
                "bad-when-unsatisfiable",
                f"{where}: whenUnsatisfiable must be DoNotSchedule or "
                f"ScheduleAnyway, got {when!r}",
            )
        )
    min_domains = constraint.get("minDomains")
    if min_domains is not None:
        if (
            isinstance(min_domains, bool)
            or not isinstance(min_domains, int)
            or min_domains <= 0
        ):
            findings.append(
                Finding(
                    "error",
                    "bad-min-domains",
                    f"{where}: minDomains must be a positive integer, "
                    f"got {min_domains!r}",
                )
            )
        elif when == "ScheduleAnyway":
            findings.append(
                Finding(
                    "error",
                    "min-domains-ignored",
                    f"{where}: minDomains only applies with "
                    "whenUnsatisfiable=DoNotSchedule; with ScheduleAnyway "
                    "it is silently ignored",
                )
            )
    match_keys = constraint.get("matchLabelKeys") or []
    if kind == "Deployment" and ROLLOUT_MATCH_KEY not in match_keys:
        findings.append(
            Finding(
                "error",
                "missing-pod-template-hash",
                f"{where}: Deployment constraint without "
                f"matchLabelKeys: [{ROLLOUT_MATCH_KEY}] counts old-"
                "ReplicaSet pods during rollouts",
            )
        )
    selector = constraint.get("labelSelector") or {}
    selector_labels = selector.get("matchLabels") or {}
    overlap = sorted(set(match_keys) & set(selector_labels))
    if overlap:
        findings.append(
            Finding(
                "error",
                "match-label-keys-overlap-selector",
                f"{where}: keys in both matchLabelKeys and "
                f"labelSelector.matchLabels: {overlap}",
            )
        )
    if selector_labels:
        mismatched = {
            k: v for k, v in selector_labels.items() if template_labels.get(k) != v
        }
        if mismatched:
            findings.append(
                Finding(
                    "error",
                    "selector-misses-template",
                    f"{where}: labelSelector {mismatched} does not match "
                    "pod template labels; spread counts no pods",
                )
            )
    taints = constraint.get("nodeTaintsPolicy")
    if taints is not None and taints not in TAINT_POLICIES:
        findings.append(
            Finding(
                "error",
                "bad-node-taints-policy",
                f"{where}: nodeTaintsPolicy must be Honor or Ignore, got {taints!r}",
            )
        )
    elif tainted_pools and taints != "Honor":
        findings.append(
            Finding(
                "error",
                "node-taints-policy-not-honor",
                f"{where}: cluster has tainted node pools but "
                f"nodeTaintsPolicy is {taints!r}; set it explicitly to "
                "Honor so skew is computed over schedulable domains",
            )
        )
    affinity = constraint.get("nodeAffinityPolicy")
    if affinity is not None and affinity not in AFFINITY_POLICIES:
        findings.append(
            Finding(
                "error",
                "bad-node-affinity-policy",
                f"{where}: nodeAffinityPolicy must be Honor or Ignore, "
                f"got {affinity!r}",
            )
        )


def validate(
    manifests: list[dict], *, tainted_node_pools: bool = False
) -> list[Finding]:
    """Lint parsed manifests; tainted_node_pools states the cluster
    fact the taint-policy rule depends on."""
    findings: list[Finding] = []
    for manifest in manifests:
        if not isinstance(manifest, dict):
            findings.append(
                Finding("error", "manifest-not-a-mapping", "manifest is not a mapping")
            )
            continue
        kind = manifest.get("kind")
        if kind not in WORKLOAD_KINDS:
            continue
        name = (manifest.get("metadata") or {}).get("name", "?")
        constraints = _pod_spec(manifest).get("topologySpreadConstraints") or []
        seen: set[tuple] = set()
        for constraint in constraints:
            _check_constraint(
                kind,
                name,
                constraint,
                _template_labels(manifest),
                tainted_node_pools,
                findings,
            )
            if isinstance(constraint, dict):
                key = (
                    constraint.get("topologyKey"),
                    constraint.get("whenUnsatisfiable"),
                )
                if key in seen:
                    findings.append(
                        Finding(
                            "warning",
                            "duplicate-constraint",
                            f"{kind}/{name}: duplicate constraint for "
                            f"topologyKey={key[0]!r} "
                            f"whenUnsatisfiable={key[1]!r}",
                        )
                    )
                seen.add(key)
    return findings


def errors(findings: list[Finding]) -> list[Finding]:
    return [f for f in findings if f.severity == "error"]


def main(argv: list[str]) -> int:
    if len(argv) not in (2, 3):
        print(
            "usage: k8s_topology_spread_lint.py MANIFESTS.json [--tainted-node-pools]",
            file=sys.stderr,
        )
        return 2
    with open(argv[1], encoding="utf-8") as fh:
        manifests = json.load(fh)
    if isinstance(manifests, dict):
        manifests = [manifests]
    findings = validate(
        manifests, tainted_node_pools="--tainted-node-pools" in argv[2:]
    )
    for finding in findings:
        print(f"{finding.severity}: [{finding.code}] {finding.message}")
    return 1 if errors(findings) else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
