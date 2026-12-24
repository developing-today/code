#!/usr/bin/env python3
"""PodDisruptionBudget audit (#25832).

Two PDB failure modes block node drains: (1) a stateless workload's
PDB still on the default unhealthyPodEvictionPolicy
IfHealthyBudget, so unhealthy pods count against the disruption
budget and a drain stalls on pods that are already broken --
stateless PDBs should set AlwaysAllow; (2) two PDBs in one
namespace selecting overlapping pods, which the eviction API
refuses to arbitrate (a pod matched by more than one PDB cannot be
evicted through the API at all). This audit flags both, plus
malformed budgets: minAvailable and maxUnavailable together,
percentages out of range, an empty selector ({} selects every pod
in the namespace), and maxUnavailable: 0 (no voluntary disruption
ever allowed).
"""
import sys

__all__ = ["audit_pdbs", "selectors_overlap", "VALID_POLICIES"]

VALID_POLICIES = ("IfHealthyBudget", "AlwaysAllow")
_STATELESS_KINDS = ("Deployment", "ReplicaSet", "ReplicationController")


def _match_labels(pdb):
    selector = pdb.get("selector")
    if selector is None:
        return None  # No selector: selects nothing (legacy).
    return selector.get("matchLabels") or {}


def _match_expressions(pdb):
    selector = pdb.get("selector") or {}
    return selector.get("matchExpressions") or []


def selectors_overlap(a, b):
    """True if two PDB label selectors can match a common pod.

    matchLabels conflict only on the same key with different
    values; an In expression conflicts with a label/expression
    that excludes all its values. Conservative: unknown operators
    are treated as overlapping rather than silently disjoint.
    """
    la, lb = _match_labels(a), _match_labels(b)
    if la is None or lb is None:
        return False
    for key in set(la) & set(lb):
        if la[key] != lb[key]:
            return False
    for expr in _match_expressions(a) + _match_expressions(b):
        if expr.get("operator") not in ("In", "NotIn",
                                        "Exists", "DoesNotExist"):
            return True
    for side, other_labels in ((a, lb), (b, la)):
        for expr in _match_expressions(side):
            key, op = expr.get("key"), expr.get("operator")
            values = expr.get("values") or []
            if op == "In" and key in other_labels \
                    and other_labels[key] not in values:
                return False
            if op == "NotIn" and key in other_labels \
                    and other_labels[key] in values:
                return False
            if op == "DoesNotExist" and key in other_labels:
                return False
    return True


def _percent_ok(value):
    if isinstance(value, str) and value.endswith("%"):
        try:
            pct = int(value[:-1])
        except ValueError:
            return False
        return 0 <= pct <= 100
    return isinstance(value, int) and not isinstance(value, bool) \
        and value >= 0


def audit_pdbs(pdbs):
    """Findings across PDB manifest dicts.

    Each: {name, namespace, selector, minAvailable,
    maxUnavailable, unhealthyPodEvictionPolicy, workload_kind,
    stateless}
    """
    findings = []
    for pdb in pdbs:
        name = pdb.get("name", "?")
        policy = pdb.get("unhealthyPodEvictionPolicy")
        if policy is not None and policy not in VALID_POLICIES:
            findings.append(
                f"{name}: unhealthyPodEvictionPolicy {policy!r} not "
                f"one of {VALID_POLICIES}")
        stateless = pdb.get("stateless") or \
            pdb.get("workload_kind") in _STATELESS_KINDS
        if stateless and policy != "AlwaysAllow":
            findings.append(
                f"{name}: stateless PDB on "
                f"{policy or 'default IfHealthyBudget'}: unhealthy "
                "pods block drains; set AlwaysAllow")
        if pdb.get("minAvailable") is not None \
                and pdb.get("maxUnavailable") is not None:
            findings.append(
                f"{name}: minAvailable and maxUnavailable are "
                "mutually exclusive")
        for field in ("minAvailable", "maxUnavailable"):
            value = pdb.get(field)
            if value is not None and not _percent_ok(value):
                findings.append(f"{name}: {field} {value!r} invalid")
        if pdb.get("maxUnavailable") in (0, "0", "0%"):
            findings.append(
                f"{name}: maxUnavailable 0 forbids every voluntary "
                "disruption, including node drains")
        labels = _match_labels(pdb)
        if labels is not None and not labels \
                and not _match_expressions(pdb):
            findings.append(
                f"{name}: empty selector {{}} selects every pod in "
                "the namespace")
    for i, a in enumerate(pdbs):
        for b in pdbs[i + 1:]:
            if a.get("namespace", "default") \
                    != b.get("namespace", "default"):
                continue
            if selectors_overlap(a, b):
                findings.append(
                    f"{a.get('name', '?')} and {b.get('name', '?')} "
                    f"select overlapping pods in namespace "
                    f"{a.get('namespace', 'default')}: eviction API "
                    "refuses pods matched by multiple PDBs")
    return findings


def _self_check():
    good = [{"name": "web", "namespace": "prod",
             "selector": {"matchLabels": {"app": "web"}},
             "minAvailable": 1, "workload_kind": "Deployment",
             "unhealthyPodEvictionPolicy": "AlwaysAllow"}]
    assert audit_pdbs(good) == []
    bad = [dict(good[0], unhealthyPodEvictionPolicy=None)]
    assert audit_pdbs(bad)
    print("k8s_pdb_audit self-check ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
