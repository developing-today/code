#!/usr/bin/env python3
"""Kubernetes Namespace naming linter (#27417).

Custom Namespace manifests must satisfy:
- RFC 1123 DNS label for metadata.name: at most 63 characters,
  lowercase alphanumerics and '-', starting and ending with an
  alphanumeric. (Namespaces are DNS labels, not subdomains: no dots.)
- The `kube-` prefix is reserved for Kubernetes system namespaces
  (kube-system, kube-public, kube-node-lease); user workloads must
  not claim it.
- The `kubernetes.io/` label prefix is reserved; the one label user
  manifests may carry is `kubernetes.io/metadata.name`, and when
  present it must equal metadata.name (the apiserver maintains it).
"""

from __future__ import annotations

import json
import re
import sys

RFC1123_LABEL_RE = re.compile(r"^[a-z0-9]([-a-z0-9]*[a-z0-9])?$")
RESERVED_PREFIX = "kube-"
RESERVED_LABEL_PREFIX = "kubernetes.io/"
ALLOWED_RESERVED_LABEL = "kubernetes.io/metadata.name"


def validate_namespace_name(name):
    """Return a list of error strings for a Namespace name."""
    errors = []
    if not isinstance(name, str) or not name:
        return ["namespace name must be a non-empty string"]
    if len(name) > 63:
        errors.append(
            "namespace name is {} characters; RFC 1123 DNS labels are "
            "at most 63".format(len(name))
        )
    if "." in name:
        errors.append(
            "namespace name {!r} contains a dot; namespaces are DNS "
            "labels, not subdomains".format(name)
        )
    elif not RFC1123_LABEL_RE.match(name):
        errors.append(
            "namespace name {!r} is not an RFC 1123 DNS label "
            "(lowercase alphanumerics and '-', starting and ending "
            "with an alphanumeric)".format(name)
        )
    if name.startswith(RESERVED_PREFIX):
        errors.append(
            "namespace name {!r} uses the reserved 'kube-' prefix, "
            "which belongs to Kubernetes system namespaces".format(name)
        )
    return errors


def validate_manifest(manifest):
    """Return findings for one parsed Namespace manifest dict."""
    findings = []
    if not isinstance(manifest, dict):
        return ["manifest must be a mapping"]
    if manifest.get("kind") != "Namespace":
        findings.append(
            "kind is {!r}, expected 'Namespace'".format(manifest.get("kind"))
        )
    metadata = manifest.get("metadata") or {}
    name = metadata.get("name")
    findings.extend(validate_namespace_name(name))
    labels = metadata.get("labels") or {}
    if isinstance(labels, dict):
        for key, value in labels.items():
            if key.startswith(RESERVED_LABEL_PREFIX):
                if key != ALLOWED_RESERVED_LABEL:
                    findings.append(
                        "label {!r} uses the reserved 'kubernetes.io/' prefix".format(
                            key
                        )
                    )
                elif value != name:
                    findings.append(
                        "label 'kubernetes.io/metadata.name' is {!r} "
                        "but metadata.name is {!r}".format(value, name)
                    )
    return findings


def main(argv):
    paths = [a for a in argv[1:] if not a.startswith("--")]
    if len(paths) != 1:
        print("usage: k8s_namespace_lint.py MANIFEST.json")
        return 2
    with open(paths[0], encoding="utf-8") as handle:
        manifest = json.load(handle)
    findings = validate_manifest(manifest)
    for finding in findings:
        print("ERROR: {}".format(finding))
    if not findings:
        print("ok: namespace manifest passes naming lint")
    return 1 if findings else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
