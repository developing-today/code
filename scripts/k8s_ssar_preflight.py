"""SelfSubjectAccessReview startup preflight pattern (#25938).

Operators/CLIs check every required verb/resource with a
SelfSubjectAccessReview *before* entering the reconciliation loop,
failing fast with a diagnostic naming each missing permission
instead of crash-looping on Forbidden errors mid-reconcile.  This
module is the documented, tested pattern: build the review objects,
evaluate the apiserver's allowed/denied answers, and raise before
any reconcile work starts.
"""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class RequiredPermission:
    verb: str
    resource: str
    api_group: str = ""
    namespace: str | None = None
    subresource: str | None = None

    def describe(self) -> str:
        group = self.api_group or "core"
        scope = (
            f" in namespace {self.namespace}" if self.namespace else " (cluster-scoped)"
        )
        sub = f"/{self.subresource}" if self.subresource else ""
        return f"{self.verb} {self.resource}{sub} ({group}){scope}"


def build_review(perm: RequiredPermission) -> dict:
    """The SelfSubjectAccessReview object to POST to the apiserver."""
    attrs: dict = {
        "verb": perm.verb,
        "resource": perm.resource,
        "group": perm.api_group,
    }
    if perm.namespace is not None:
        attrs["namespace"] = perm.namespace
    if perm.subresource is not None:
        attrs["subresource"] = perm.subresource
    return {
        "apiVersion": "authorization.k8s.io/v1",
        "kind": "SelfSubjectAccessReview",
        "spec": {"resourceAttributes": attrs},
    }


def missing_permissions(
    required: list[RequiredPermission], allowed: dict[RequiredPermission, bool]
) -> list[RequiredPermission]:
    """Required permissions the apiserver denied (or never answered)."""
    return [p for p in required if not allowed.get(p, False)]


def diagnostic(missing: list[RequiredPermission]) -> str:
    lines = ["missing required permissions (SelfSubjectAccessReview denied):"]
    lines += [f"  - {p.describe()}" for p in missing]
    lines.append("grant these via RBAC before starting reconciliation")
    return "\n".join(lines)


def preflight(required, checker) -> None:
    """Run checker(perm) -> bool for each; raise before reconciling."""
    allowed = {p: bool(checker(p)) for p in required}
    missing = missing_permissions(required, allowed)
    if missing:
        raise PermissionError(diagnostic(missing))
