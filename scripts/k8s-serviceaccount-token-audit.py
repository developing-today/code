#!/usr/bin/env python3
"""Kubernetes ServiceAccount token audit (#24901).

Oracle: Kubernetes bound service account tokens. A pod that does not
call the kube-apiserver must not receive an auto-mounted service
account token: its pod spec sets `automountServiceAccountToken: false`.
A pod that does call an external service with a Kubernetes-issued
token uses a dedicated projected `serviceAccountToken` volume with a
scoped `audience` (and a bounded `expirationSeconds`, so the kubelet
rotates it) instead of the default auto-mounted token.

Rule, applied per manifest file in the live tree: a file that declares
a Pod-spec-bearing kind (Pod, Deployment, StatefulSet, DaemonSet,
ReplicaSet, ReplicationController, Job, CronJob) must either
- set `automountServiceAccountToken: false`, or
- carry a projected serviceAccountToken volume with an `audience:`.
`automountServiceAccountToken: true` anywhere is always a violation.

Scope: the live tree. Excluded, deliberately:
- `doc/**` -- dated research records; frozen, never applied.
- `.github/**` -- GitHub Actions workflows run on CI runners, not on
  cluster pod specs.
- `pkgs/id/preservation/fixtures/**` -- frozen recovery fixtures.

At audit time (2026-12-13) the live tree declares no Pod-spec-bearing
workloads at all -- the cluster surface is GitOps configuration
(Gateway / NetworkPolicy / Kustomization / ArgoCD) whose workloads are
rendered from upstream charts outside this repo -- and repo-wide
search finds neither `automountServiceAccountToken` nor
`serviceAccountName`. This script pins that posture: the first
in-repo pod spec to appear must arrive compliant.

Usage: python3 scripts/k8s-serviceaccount-token-audit.py [repo-root]
Exit code 0 when compliant, 1 with one line per violation otherwise.
"""

import re
import sys
from pathlib import Path

EXCLUDED_PREFIXES = ("doc/", ".github/", "pkgs/id/preservation/fixtures/")
POD_KINDS = (
    "Pod",
    "Deployment",
    "StatefulSet",
    "DaemonSet",
    "ReplicaSet",
    "ReplicationController",
    "Job",
    "CronJob",
)
KIND_RE = re.compile(r"^kind:\s*(\w+)\s*$", re.M)
AUTOMOUNT_FALSE_RE = re.compile(r"automountServiceAccountToken:\s*false\b")
AUTOMOUNT_TRUE_RE = re.compile(r"automountServiceAccountToken:\s*true\b")
PROJECTED_SA_TOKEN_RE = re.compile(
    r"serviceAccountToken:\s*\n(?:.*\n)*?\s*audience:\s*\S+"
)


def main() -> int:
    root = Path(sys.argv[1] if len(sys.argv) > 1 else ".")
    violations: list[str] = []
    checked = 0
    for path in sorted(root.rglob("*.yaml")) + sorted(root.rglob("*.yml")):
        rel = path.relative_to(root).as_posix()
        if rel.startswith(EXCLUDED_PREFIXES):
            continue
        text = path.read_text(errors="replace")
        if AUTOMOUNT_TRUE_RE.search(text):
            violations.append(f"{rel}: automountServiceAccountToken: true")
            continue
        kinds = set(KIND_RE.findall(text)) & set(POD_KINDS)
        if not kinds:
            continue
        checked += 1
        if AUTOMOUNT_FALSE_RE.search(text):
            continue
        if "serviceAccountToken:" in text and PROJECTED_SA_TOKEN_RE.search(text):
            continue
        violations.append(
            f"{rel}: pod-bearing kind(s) {sorted(kinds)} without "
            "automountServiceAccountToken: false or a projected "
            "serviceAccountToken volume with a scoped audience"
        )
    for v in violations:
        print(f"violation: {v}")
    print(
        f"pod-bearing manifest files checked: {checked}, violations: {len(violations)}"
    )
    return 1 if violations else 0


if __name__ == "__main__":
    sys.exit(main())
