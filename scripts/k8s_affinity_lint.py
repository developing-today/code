#!/usr/bin/env python3
"""Kubernetes affinity schema/manifest lint (#27311).

Affinity blocks fail late and confusingly: an operator typo or a
``values`` list on an ``Exists`` expression is rejected by the
apiserver (or, worse, accepted into a term that never matches), a
podAntiAffinity term without ``topologyKey`` is invalid, and
``matchLabelKeys``/``mismatchLabelKeys`` (KEP-3838) have consistency
rules that are easy to violate by copy-paste.  This lint checks a Pod
spec dict (plain dicts, no YAML library) for:

* nodeAffinity ``matchExpressions`` operator sets -- In/NotIn need a
  non-empty ``values`` list; Exists/DoesNotExist must not carry
  values; Gt/Lt need exactly one integer value; unknown operators
  are findings.  ``matchFields`` only allows In/NotIn.
* preferred terms carry a weight in 1..100 (node and pod affinity).
* podAffinity/podAntiAffinity terms (required and preferred) carry a
  non-empty ``topologyKey``; a custom topology key must be a
  qualified name (contain ``/``) rather than a bare word that can
  never be a node label the scheduler knows.
* ``matchLabelKeys``/``mismatchLabelKeys``: valid label keys, no
  duplicates, disjoint from each other, and a matchLabelKey must not
  also be pinned in the term's ``labelSelector.matchLabels`` -- the
  key's value is supposed to come from the incoming Pod, so pinning
  it defeats the mechanism.
"""

from __future__ import annotations

import re
import sys

_NODE_OPERATORS = {"In", "NotIn", "Exists", "DoesNotExist", "Gt", "Lt"}
_FIELD_OPERATORS = {"In", "NotIn"}
_WELL_KNOWN_TOPOLOGY = {
    "kubernetes.io/hostname",
    "topology.kubernetes.io/zone",
    "topology.kubernetes.io/region",
}
_LABEL_KEY_RE = re.compile(
    r"^([a-z0-9]([-a-z0-9]*[a-z0-9])?(\.[a-z0-9]([-a-z0-9]*[a-z0-9])?)*\/)?"
    r"[A-Za-z0-9]([-_A-Za-z0-9.]*[A-Za-z0-9])?$"
)


def valid_label_key(key):
    return (
        isinstance(key, str)
        and 0 < len(key) <= 253
        and bool(_LABEL_KEY_RE.match(key))
        and len(key.rsplit("/", 1)[-1]) <= 63
    )


def _check_expression(expr, allowed, where, findings):
    key = expr.get("key")
    operator = expr.get("operator")
    values = expr.get("values")
    if not valid_label_key(key):
        findings.append(
            "{}: key {!r} is not a valid label key".format(where, key)
        )
    if operator not in allowed:
        findings.append(
            "{}: operator {!r} is not one of {}".format(
                where, operator, "/".join(sorted(allowed))
            )
        )
        return
    if operator in ("In", "NotIn"):
        if not values:
            findings.append(
                "{}: operator {} requires a non-empty values "
                "list".format(where, operator)
            )
    elif operator in ("Exists", "DoesNotExist"):
        if values:
            findings.append(
                "{}: operator {} must not carry values; the key's "
                "presence is the whole test".format(where, operator)
            )
    elif operator in ("Gt", "Lt"):
        if not values or len(values) != 1:
            findings.append(
                "{}: operator {} requires exactly one value".format(
                    where, operator
                )
            )
        else:
            try:
                int(str(values[0]), 10)
            except ValueError:
                findings.append(
                    "{}: operator {} value {!r} is not an "
                    "integer".format(where, operator, values[0])
                )


def _check_weight(term, where, findings):
    weight = term.get("weight")
    if not isinstance(weight, int) or not 1 <= weight <= 100:
        findings.append(
            "{}: preferred term weight {!r} must be an integer in "
            "1..100".format(where, weight)
        )


def _check_node_affinity(affinity, findings):
    node = affinity.get("nodeAffinity") or {}
    required = node.get("requiredDuringSchedulingIgnoredDuringExecution")
    if required:
        terms = required.get("nodeSelectorTerms")
        if not terms:
            findings.append(
                "nodeAffinity required block has no nodeSelectorTerms"
            )
        for idx, term in enumerate(terms or []):
            where = "nodeAffinity required term {}".format(idx)
            for expr in term.get("matchExpressions") or []:
                _check_expression(expr, _NODE_OPERATORS, where, findings)
            for expr in term.get("matchFields") or []:
                _check_expression(expr, _FIELD_OPERATORS, where, findings)
    preferred = node.get(
        "preferredDuringSchedulingIgnoredDuringExecution"
    ) or []
    for idx, term in enumerate(preferred):
        where = "nodeAffinity preferred term {}".format(idx)
        _check_weight(term, where, findings)
        preference = term.get("preference") or {}
        for expr in preference.get("matchExpressions") or []:
            _check_expression(expr, _NODE_OPERATORS, where, findings)
        for expr in preference.get("matchFields") or []:
            _check_expression(expr, _FIELD_OPERATORS, where, findings)


def _check_pod_term(term, where, findings):
    topology = term.get("topologyKey")
    if not topology or not str(topology).strip():
        findings.append(
            "{}: topologyKey is required; without it the term has "
            "no failure domain to spread across".format(where)
        )
    elif topology not in _WELL_KNOWN_TOPOLOGY and "/" not in topology:
        findings.append(
            "{}: topologyKey {!r} is neither a well-known key nor a "
            "qualified name (prefix/name); a bare word will not "
            "match node labels".format(where, topology)
        )
    match_keys = term.get("matchLabelKeys") or []
    mismatch_keys = term.get("mismatchLabelKeys") or []
    for label, keys in (
        ("matchLabelKeys", match_keys),
        ("mismatchLabelKeys", mismatch_keys),
    ):
        seen = set()
        for key in keys:
            if not valid_label_key(key):
                findings.append(
                    "{}: {} entry {!r} is not a valid label "
                    "key".format(where, label, key)
                )
            if key in seen:
                findings.append(
                    "{}: {} repeats {!r}".format(where, label, key)
                )
            seen.add(key)
    overlap = set(match_keys) & set(mismatch_keys)
    if overlap:
        findings.append(
            "{}: {} appear in both matchLabelKeys and "
            "mismatchLabelKeys; a key cannot be required to match "
            "and to differ".format(where, sorted(overlap))
        )
    pinned = (
        (term.get("labelSelector") or {}).get("matchLabels") or {}
    )
    for key in match_keys:
        if key in pinned:
            findings.append(
                "{}: matchLabelKeys entry {!r} is also pinned in "
                "labelSelector.matchLabels; its value must come "
                "from the incoming Pod, not a fixed pin".format(
                    where, key
                )
            )


def _check_pod_affinity(affinity, findings):
    for kind in ("podAffinity", "podAntiAffinity"):
        block = affinity.get(kind) or {}
        required = (
            block.get("requiredDuringSchedulingIgnoredDuringExecution")
            or []
        )
        for idx, term in enumerate(required):
            _check_pod_term(
                term, "{} required term {}".format(kind, idx), findings
            )
        preferred = (
            block.get("preferredDuringSchedulingIgnoredDuringExecution")
            or []
        )
        for idx, term in enumerate(preferred):
            where = "{} preferred term {}".format(kind, idx)
            _check_weight(term, where, findings)
            _check_pod_term(term.get("podAffinityTerm") or {}, where, findings)


def audit_affinity(pod):
    """Return findings for a Pod dict's affinity block."""
    spec = pod.get("spec") or pod
    affinity = spec.get("affinity")
    if not affinity:
        return []
    findings = []
    _check_node_affinity(affinity, findings)
    _check_pod_affinity(affinity, findings)
    return findings


def _self_check():
    good = {
        "spec": {
            "affinity": {
                "nodeAffinity": {
                    "requiredDuringSchedulingIgnoredDuringExecution": {
                        "nodeSelectorTerms": [
                            {
                                "matchExpressions": [
                                    {
                                        "key": "topology.kubernetes.io/zone",
                                        "operator": "In",
                                        "values": ["a", "b"],
                                    },
                                    {
                                        "key": "gpu",
                                        "operator": "Exists",
                                    },
                                ]
                            }
                        ]
                    }
                },
                "podAntiAffinity": {
                    "requiredDuringSchedulingIgnoredDuringExecution": [
                        {
                            "topologyKey": "kubernetes.io/hostname",
                            "labelSelector": {
                                "matchLabels": {"app": "web"}
                            },
                            "matchLabelKeys": ["version"],
                        }
                    ]
                },
            }
        }
    }
    assert audit_affinity(good) == []
    bad = {
        "spec": {
            "affinity": {
                "podAntiAffinity": {
                    "requiredDuringSchedulingIgnoredDuringExecution": [
                        {"labelSelector": {"matchLabels": {"app": "web"}}}
                    ]
                }
            }
        }
    }
    assert audit_affinity(bad)
    print("k8s_affinity_lint self-check ok")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
