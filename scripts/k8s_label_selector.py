"""Kubernetes LabelSelector validation and matching (issue #27446).

Implements the metav1.LabelSelector contract as a pure model:

* a null (None) selector matches no objects;
* an empty selector ({}) matches all objects;
* matchLabels and matchExpressions are conjunctive (AND);
* label keys are [prefix/]name, name <= 63 chars, prefix a DNS
  subdomain <= 253 chars; label values are <= 63 chars;
* In/NotIn require a non-empty values list, Exists/DoesNotExist
  require an empty one.

Grounded in doc/20261217202803_research_supplement-k8s-labels-selectors-equality-set-based/README.md
(batch 21513-b314 Track F, cells F415-F417). Refs #21513, #18437, #20785.
Library module; no command line (operator-script contract #3352).
"""

from __future__ import annotations

import re

_NAME_RE = re.compile(r"^[A-Za-z0-9]([-A-Za-z0-9_.]*[A-Za-z0-9])?$")
_DNS_LABEL_RE = re.compile(r"^[a-z0-9]([-a-z0-9]*[a-z0-9])?$")
OPERATORS = ("In", "NotIn", "Exists", "DoesNotExist")
RESERVED_PREFIXES = ("kubernetes.io", "k8s.io")


def validate_label_key(key: object) -> list[str]:
    """Return validation errors for a label key (empty list = valid)."""
    if not isinstance(key, str) or not key:
        return [f"label key must be a non-empty string: {key!r}"]
    errors: list[str] = []
    parts = key.split("/")
    if len(parts) > 2:
        return [f"label key {key!r} has more than one '/'"]
    if len(parts) == 2:
        prefix, name = parts
        if len(prefix) > 253:
            errors.append(f"label key prefix exceeds 253 chars: {prefix!r}")
        if not prefix or any(
            len(label) > 63 or not _DNS_LABEL_RE.match(label)
            for label in prefix.split(".")
        ):
            errors.append(f"label key prefix is not a DNS subdomain: {prefix!r}")
        if prefix in RESERVED_PREFIXES or prefix.endswith(
            tuple("." + p for p in RESERVED_PREFIXES)
        ):
            errors.append(
                f"label key prefix is reserved for Kubernetes core: {prefix!r}"
            )
    else:
        name = parts[0]
    if not name or len(name) > 63:
        errors.append(f"label key name must be 1-63 chars: {name!r}")
    elif not _NAME_RE.match(name):
        errors.append(
            f"label key name must start/end alphanumeric and contain only "
            f"[-A-Za-z0-9_.]: {name!r}"
        )
    return errors


def validate_label_value(value: object) -> list[str]:
    """Return validation errors for a label value (empty string is valid)."""
    if not isinstance(value, str):
        return [f"label value must be a string: {value!r}"]
    if len(value) > 63:
        return [f"label value exceeds 63 chars: {value!r}"]
    if value and not _NAME_RE.match(value):
        return [
            f"label value must start/end alphanumeric and contain only "
            f"[-A-Za-z0-9_.]: {value!r}"
        ]
    return []


def validate_selector(selector: object) -> list[str]:
    """Return validation errors for a LabelSelector dict (None is valid)."""
    if selector is None:
        return []
    if not isinstance(selector, dict):
        return [f"selector must be a dict or None: {selector!r}"]
    errors: list[str] = []
    unknown = set(selector) - {"matchLabels", "matchExpressions"}
    if unknown:
        errors.append(f"unknown selector fields: {sorted(unknown)}")
    match_labels = selector.get("matchLabels") or {}
    if not isinstance(match_labels, dict):
        errors.append("matchLabels must be a dict")
    else:
        for key, value in match_labels.items():
            errors += validate_label_key(key)
            errors += validate_label_value(value)
    expressions = selector.get("matchExpressions") or []
    if not isinstance(expressions, list):
        errors.append("matchExpressions must be a list")
        return errors
    for expr in expressions:
        if not isinstance(expr, dict):
            errors.append(f"matchExpression must be a dict: {expr!r}")
            continue
        errors += validate_label_key(expr.get("key"))
        operator = expr.get("operator")
        values = expr.get("values") or []
        if operator not in OPERATORS:
            errors.append(f"operator must be one of {OPERATORS}: {operator!r}")
            continue
        if not isinstance(values, list):
            errors.append("values must be a list")
            continue
        if operator in ("In", "NotIn") and not values:
            errors.append(f"{operator} requires a non-empty values list")
        if operator in ("Exists", "DoesNotExist") and values:
            errors.append(f"{operator} requires an empty values list")
        if len(set(map(str, values))) != len(values):
            errors.append(f"duplicate values in {operator} expression: {values!r}")
        for value in values:
            errors += validate_label_value(value)
    return errors


def matches(selector: dict | None, labels: dict[str, str]) -> bool:
    """True when `labels` satisfies `selector` (None matches nothing)."""
    if selector is None:
        return False
    errors = validate_selector(selector)
    if errors:
        raise ValueError("; ".join(errors))
    for key, value in (selector.get("matchLabels") or {}).items():
        if labels.get(key) != value:
            return False
    for expr in selector.get("matchExpressions") or []:
        key, operator = expr["key"], expr["operator"]
        values = expr.get("values") or []
        present = key in labels
        if operator == "In" and labels.get(key) not in values:
            return False
        if operator == "NotIn" and present and labels[key] in values:
            return False
        if operator == "Exists" and not present:
            return False
        if operator == "DoesNotExist" and present:
            return False
    return True
