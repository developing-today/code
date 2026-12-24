#!/usr/bin/env python3
"""Graph-manipulating app-kind policy core (#21458).

New app kinds that manipulate the graph — Live Dashboard,
External Creator, Namespace Curator, External Bridge, L6
Tournament Gatherer — each get a bounded capability envelope:
what graph verbs they may use, whether they may write, and
whether external input may drive them.  An app may only act
inside its kind's envelope; widening requires a new kind
declaration, never a runtime flag.  External-facing kinds
(Creator/Bridge) never write without a named grant, and the
Tournament Gatherer may only gather, never mutate matches.
Pure decision core; app wiring stays with the umbrella.
"""
from __future__ import annotations

from dataclasses import dataclass

# kind -> (verbs, may_write, external_input)
KINDS = {
    "live_dashboard": (frozenset({"read", "subscribe"}), False, False),
    "external_creator": (frozenset({"read", "propose"}), False, True),
    "namespace_curator": (frozenset({"read", "propose", "apply"}), True, False),
    "external_bridge": (frozenset({"read", "relay"}), False, True),
    "tournament_gatherer": (frozenset({"read", "gather"}), False, False),
}

WRITE_VERBS = frozenset({"apply", "mutate", "delete"})


@dataclass(frozen=True)
class AppDecl:
    kind: str
    namespace: str
    write_grant: str = ""      # named grant, required for external write
    external_endpoint: str = ""


def validate_decl(decl: AppDecl) -> list:
    findings = []
    if decl.kind not in KINDS:
        return [f"unknown app kind: {decl.kind}"]
    if not decl.namespace.strip():
        findings.append("app must declare a namespace scope")
    verbs, may_write, external = KINDS[decl.kind]
    if external and not decl.external_endpoint.strip():
        findings.append(f"{decl.kind} must name its external endpoint")
    if not external and decl.external_endpoint:
        findings.append(f"{decl.kind} takes no external input; endpoint refused")
    if decl.write_grant and not may_write and decl.kind != "external_creator":
        findings.append(f"{decl.kind} may not hold a write grant")
    return findings


def may_act(decl: AppDecl, verb: str, *, target_namespace: str) -> tuple:
    """(allowed, reason).  Envelope first, namespace second,
    write grant last — a refusal names the binding rule."""
    if decl.kind not in KINDS:
        return False, f"unknown app kind: {decl.kind}"
    verbs, may_write, external = KINDS[decl.kind]
    if verb in WRITE_VERBS and verb not in verbs:
        if decl.kind == "external_creator" and decl.write_grant:
            pass  # granted creator writes fall through to namespace check
        else:
            return False, f"{decl.kind} may not {verb} (envelope: {sorted(verbs)})"
    elif verb not in verbs and verb not in WRITE_VERBS:
        return False, f"{decl.kind} has no verb {verb}"
    if target_namespace != decl.namespace:
        return False, "cross-namespace action refused"
    if verb in WRITE_VERBS and external and not decl.write_grant:
        return False, "external kind writes only under a named grant"
    return True, "within envelope"


def _self_check() -> None:
    dash = AppDecl("live_dashboard", "ns1")
    assert may_act(dash, "read", target_namespace="ns1")[0]
    assert not may_act(dash, "apply", target_namespace="ns1")[0]
    creator = AppDecl("external_creator", "ns1", external_endpoint="https://x")
    assert not may_act(creator, "apply", target_namespace="ns1")[0]
    granted = AppDecl("external_creator", "ns1", write_grant="g1",
                      external_endpoint="https://x")
    assert may_act(granted, "apply", target_namespace="ns1")[0]
    assert not may_act(granted, "apply", target_namespace="other")[0]
    print("graph_app_kind_policy self-check ok")


if __name__ == "__main__":
    _self_check()
