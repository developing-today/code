#!/usr/bin/env python3
"""Kubernetes Ingress networking.k8s.io/v1 portability lint (#25353).

Flag the deprecated kubernetes.io/ingress.class annotation, missing
ingressClassName, non-portable pathType: ImplementationSpecific (and
missing/invalid path types), ambiguous duplicate Prefix/Exact paths
for the same host, and malformed defaultBackend, before a controller
upgrade reinterprets them.
"""

import sys

DEPRECATED = "kubernetes.io/ingress.class"
PATH_TYPES = ("Exact", "Prefix", "ImplementationSpecific")


def audit(ingresses):
    findings = []
    if not ingresses:
        return ["ingresses: none supplied, portability unverified"]
    for ing in ingresses:
        if not isinstance(ing, dict):
            findings.append("ingress: not a mapping")
            continue
        name = ing.get("name") or "ingress"
        ann = ing.get("annotations") or {}
        spec = ing.get("spec") or {}
        cls = spec.get("ingressClassName")
        if DEPRECATED in ann:
            findings.append(
                f"{name}: deprecated {DEPRECATED} annotation; use spec.ingressClassName"
            )
            if cls and ann[DEPRECATED] != cls:
                findings.append(
                    f"{name}: annotation class "
                    f"{ann[DEPRECATED]!r} disagrees with "
                    f"ingressClassName {cls!r}"
                )
        elif not cls:
            findings.append(
                f"{name}: no spec.ingressClassName, class depends on cluster default"
            )
        backend = spec.get("defaultBackend")
        rules = spec.get("rules") or []
        if backend is not None:
            svc = (backend.get("service") or {}) if isinstance(backend, dict) else {}
            if not svc.get("name") or not (svc.get("port") or {}):
                findings.append(f"{name}: defaultBackend without service name/port")
        if not rules and backend is None:
            findings.append(f"{name}: no rules and no defaultBackend")
        seen = {}
        for rule in rules:
            if not isinstance(rule, dict):
                findings.append(f"{name}: rule not a mapping")
                continue
            host = rule.get("host") or ""
            if host != host.lower():
                findings.append(f"{name}: host {host!r} not lowercase")
            for p in rule.get("paths") or []:
                if not isinstance(p, dict):
                    findings.append(f"{name}: path entry not a mapping")
                    continue
                path, ptype = p.get("path") or "", p.get("pathType")
                if ptype is None:
                    findings.append(f"{name}: path {path!r} without explicit pathType")
                    continue
                if ptype not in PATH_TYPES:
                    findings.append(
                        f"{name}: pathType={ptype!r} not one of {PATH_TYPES}"
                    )
                    continue
                if ptype == "ImplementationSpecific":
                    findings.append(
                        f"{name}: path {path!r} pathType "
                        "ImplementationSpecific is not portable"
                    )
                if ptype in ("Exact", "Prefix") and not path.startswith("/"):
                    findings.append(f"{name}: {ptype} path {path!r} must start with /")
                key = (host, path)
                if key in seen and seen[key] != ptype:
                    findings.append(
                        f"{name}: {host}{path} declared as both "
                        f"{seen[key]} and {ptype}, ambiguous"
                    )
                elif key in seen:
                    findings.append(f"{name}: duplicate {ptype} path {host}{path}")
                seen[key] = ptype
    return findings


def _self_check():
    good = [
        {
            "name": "web",
            "annotations": {},
            "spec": {
                "ingressClassName": "nginx",
                "rules": [
                    {
                        "host": "example.com",
                        "paths": [
                            {"path": "/api", "pathType": "Prefix"},
                            {"path": "/healthz", "pathType": "Exact"},
                        ],
                    }
                ],
            },
        }
    ]
    assert audit(good) == [], audit(good)
    bad = [
        {
            "name": "old",
            "annotations": {DEPRECATED: "nginx"},
            "spec": {
                "rules": [
                    {
                        "host": "example.com",
                        "paths": [
                            {"path": "/api", "pathType": "ImplementationSpecific"}
                        ],
                    }
                ]
            },
        }
    ]
    f = audit(bad)
    assert any("deprecated" in x for x in f), f
    assert any("not portable" in x for x in f), f
    print("k8s_ingress_portability_lint self-check ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
