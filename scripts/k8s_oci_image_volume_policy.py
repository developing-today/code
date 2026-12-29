#!/usr/bin/env python3
"""Kubernetes OCI image-volume registry allowlist policy check (#26531).

Static validator (stdlib only; caller parses YAML/JSON into dicts) for
the ValidatingAdmissionPolicy that guards ``spec.volumes[].image``
(KEP-4639 image volumes, GA-track in Kubernetes v1.35):

- The policy is ``admissionregistration.k8s.io/v1``
  ``ValidatingAdmissionPolicy`` with ``failurePolicy: Fail`` -- a
  fail-open policy is an allowlist in name only.
- ``matchConstraints`` must actually select pods on CREATE and UPDATE,
  or the CEL never runs.
- The CEL validations must reference the image volumes
  (``volumes`` + ``image`` + ``reference``), name every approved
  registry host, and -- on production clusters -- require an immutable
  ``sha256:`` digest pin.
- ``check_image_reference`` is the same rule applied to one reference:
  the registry host must be approved (a bare ``repo:tag`` is docker.io
  and is rejected unless explicitly approved), ``:latest`` is always
  rejected, and production requires ``@sha256:<64 hex>``.

Source supplement: research-supplement-k8s-oci-image-volumes-21513-b242-v1
Refs #21513, #18437, #20785.
"""

from __future__ import annotations

import re
import sys
from dataclasses import dataclass

_DIGEST = re.compile(r"@sha256:([0-9a-f]{64})$")
_TAG = re.compile(r":([A-Za-z0-9_][A-Za-z0-9_.\-]{0,127})$")


@dataclass(frozen=True)
class Finding:
    severity: str  # "error" | "warning"
    code: str
    message: str


def registry_host(reference: str) -> str:
    """Registry host of an image reference; docker.io when implicit."""
    first = reference.split("/", 1)[0]
    if "/" not in reference or not (
        "." in first or ":" in first or first == "localhost"
    ):
        return "docker.io"
    return first


def check_image_reference(
    reference: str, approved: list[str], production: bool = True
) -> list[Finding]:
    findings: list[Finding] = []
    if not reference or not isinstance(reference, str):
        return [Finding("error", "empty-reference", "image volume reference is empty")]
    host = registry_host(reference)
    if host not in approved:
        findings.append(
            Finding(
                "error",
                "registry-not-approved",
                f"registry {host!r} is not in the approved allowlist {approved!r}",
            )
        )
    name_part = reference.split("@", 1)[0]
    tag_match = _TAG.search(name_part.rsplit("/", 1)[-1])
    tag = tag_match.group(1) if tag_match else None
    if tag == "latest":
        findings.append(
            Finding(
                "error",
                "latest-tag",
                ":latest is a moving target and is never an immutable pin",
            )
        )
    if production and not _DIGEST.search(reference):
        findings.append(
            Finding(
                "error",
                "digest-required",
                "production image volumes require an immutable "
                "@sha256:<64 hex> digest pin",
            )
        )
    if "@" in reference and not _DIGEST.search(reference):
        findings.append(
            Finding(
                "error",
                "malformed-digest",
                "digest pin is not @sha256:<64 lowercase hex>",
            )
        )
    return findings


def validate_policy(
    policy: dict, approved: list[str], production: bool = True
) -> list[Finding]:
    findings: list[Finding] = []
    if not isinstance(policy, dict):
        return [Finding("error", "not-a-mapping", "policy must be a mapping")]
    if policy.get("apiVersion") != "admissionregistration.k8s.io/v1":
        findings.append(
            Finding(
                "error",
                "api-version",
                "apiVersion must be admissionregistration.k8s.io/v1",
            )
        )
    if policy.get("kind") != "ValidatingAdmissionPolicy":
        findings.append(
            Finding("error", "kind", "kind must be ValidatingAdmissionPolicy")
        )
    spec = policy.get("spec") or {}
    if spec.get("failurePolicy") != "Fail":
        findings.append(
            Finding(
                "error",
                "failure-policy",
                "failurePolicy must be Fail; Ignore fails open",
            )
        )
    rules = (spec.get("matchConstraints") or {}).get("resourceRules") or []
    selects_pods = any(
        "pods" in (rule.get("resources") or [])
        and {"CREATE", "UPDATE"} <= set(rule.get("operations") or [])
        for rule in rules
        if isinstance(rule, dict)
    )
    if not selects_pods:
        findings.append(
            Finding(
                "error",
                "match-constraints",
                "matchConstraints must select pods on CREATE and UPDATE",
            )
        )
    expressions = " ".join(
        str(v.get("expression", ""))
        for v in (spec.get("validations") or [])
        if isinstance(v, dict)
    )
    if not expressions:
        findings.append(
            Finding("error", "no-validations", "policy has no CEL validations")
        )
        return findings
    for needle, code in (
        ("volumes", "cel-volumes"),
        ("image", "cel-image"),
        ("reference", "cel-reference"),
    ):
        if needle not in expressions:
            findings.append(
                Finding(
                    "error",
                    code,
                    f"CEL validations never reference {needle!r}; the "
                    "image volumes are not actually checked",
                )
            )
    for host in approved:
        if host not in expressions:
            findings.append(
                Finding(
                    "error",
                    "cel-registry-missing",
                    f"approved registry {host!r} is not named in the CEL; "
                    "policy and allowlist have drifted",
                )
            )
    if production and "sha256:" not in expressions:
        findings.append(
            Finding(
                "error",
                "cel-digest-missing",
                "production CEL must require a sha256: digest pin",
            )
        )
    return findings


def errors(findings: list[Finding]) -> list[Finding]:
    return [f for f in findings if f.severity == "error"]


def main(argv: list[str]) -> int:
    print(
        "k8s-oci-image-volume-policy: import validate_policy / "
        "check_image_reference; see module docstring (#26531)"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
