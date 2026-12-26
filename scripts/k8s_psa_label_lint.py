#!/usr/bin/env python3
"""Kubernetes Pod Security Admission label lint (#25575).

Every workload namespace must set pod-security.kubernetes.io/enforce,
privileged is allowed only for explicit system namespaces, and enforce
must pin enforce-version (v1.xx) so a cluster upgrade cannot silently
tighten or loosen admission.
"""

import re
import sys

PREFIX = "pod-security.kubernetes.io/"
LEVELS = ("privileged", "baseline", "restricted")
VERSION_RE = re.compile(r"^v1\.\d+$")


def audit(namespaces, system_allowlist=()):
    findings = []
    allow = set(system_allowlist or ())
    if not namespaces:
        return ["namespaces: none supplied, PSA coverage unverified"]
    for ns in namespaces:
        if not isinstance(ns, dict) or not ns.get("name"):
            findings.append("namespace: missing name")
            continue
        name = ns["name"]
        labels = ns.get("labels") or {}
        enforce = labels.get(PREFIX + "enforce")
        if enforce is None:
            findings.append(f"{name}: missing {PREFIX}enforce label")
            continue
        if enforce not in LEVELS:
            findings.append(f"{name}: enforce={enforce!r} not one of {LEVELS}")
            continue
        if enforce == "privileged" and name not in allow:
            findings.append(
                f"{name}: enforce=privileged outside system-namespace allowlist"
            )
        version = labels.get(PREFIX + "enforce-version")
        if version is None:
            findings.append(f"{name}: enforce without pinned enforce-version")
        elif version == "latest":
            findings.append(f"{name}: enforce-version=latest is not a pin (use v1.xx)")
        elif not VERSION_RE.match(str(version)):
            findings.append(f"{name}: enforce-version={version!r} not of form v1.xx")
        for mode in ("audit", "warn"):
            level = labels.get(PREFIX + mode)
            if level is not None and level not in LEVELS:
                findings.append(f"{name}: {mode}={level!r} not one of {LEVELS}")
            if (
                level is not None
                and labels.get(PREFIX + mode + "-version") is None
                and version is not None
            ):
                findings.append(f"{name}: {mode} set without {mode}-version pin")
    return findings


def _self_check():
    good = [
        {
            "name": "app",
            "labels": {
                PREFIX + "enforce": "restricted",
                PREFIX + "enforce-version": "v1.30",
            },
        }
    ]
    assert audit(good) == [], audit(good)
    bad = [{"name": "app", "labels": {PREFIX + "enforce": "privileged"}}]
    assert len(audit(bad)) == 2
    print("k8s_psa_label_lint self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
