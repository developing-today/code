#!/usr/bin/env python3
"""Capability-requirement expression core, id-cap-expr/1 (#21539).

Pure evaluation of a capability-requirement expression against the set
of capabilities actually granted to an app:

    {"cap": "fs.read"}                       required capability
    {"all": [expr, ...]}                     every clause required
    {"any": [expr, ...]}                     one clause suffices
    {"optional": expr, "name": "cache"}      never blocks startup

An absent optional capability is a clean skip: it records an outcome
the app can probe with optional_granted() and never emits a denied
want.  cap_state_event() renders the deterministic bootstrap event
(participant 0) listing granted capabilities and optional outcomes.
The RocCap runtime ABI and journal wiring stay with the umbrella.
"""

import hashlib
import json
import re
from dataclasses import dataclass, field

_CAP_RE = re.compile(r"^[a-z][a-z0-9_-]*(\.[a-z][a-z0-9_-]*)+$")


class CapExprError(ValueError):
    """Malformed id-cap-expr/1 expression."""


@dataclass
class Outcome:
    satisfied: bool
    granted: frozenset
    missing_required: frozenset
    optional: dict = field(default_factory=dict)
    denied_wants: tuple = ()


def _validate(expr, path="expr"):
    if not isinstance(expr, dict) or not expr:
        raise CapExprError(f"{path}: expression must be a non-empty object")
    keys = set(expr)
    if keys == {"cap"}:
        if not isinstance(expr["cap"], str) or not _CAP_RE.match(expr["cap"]):
            raise CapExprError(f"{path}: invalid capability name {expr['cap']!r}")
    elif keys in ({"all"}, {"any"}):
        kind = next(iter(keys))
        if not isinstance(expr[kind], list) or not expr[kind]:
            raise CapExprError(f"{path}: {kind} needs a non-empty list")
        for i, sub in enumerate(expr[kind]):
            _validate(sub, f"{path}.{kind}[{i}]")
    elif keys == {"optional", "name"}:
        if not isinstance(expr["name"], str) or not expr["name"]:
            raise CapExprError(f"{path}: optional clause needs a name")
        _validate(expr["optional"], f"{path}.optional")
    else:
        raise CapExprError(f"{path}: unknown expression keys {sorted(keys)}")


def _eval(expr, granted, optional, missing, denied, inside_optional):
    if "cap" in expr:
        ok = expr["cap"] in granted
        if not ok and not inside_optional:
            missing.add(expr["cap"])
            denied.append(expr["cap"])
        return ok
    if "all" in expr:
        results = [
            _eval(s, granted, optional, missing, denied, inside_optional)
            for s in expr["all"]
        ]
        return all(results)
    if "any" in expr:
        # A satisfied alternative discharges the misses of the others:
        # only report missing/denied when no alternative holds.
        sub_missing, sub_denied = set(), []
        for sub in expr["any"]:
            m, d = set(), []
            if _eval(sub, granted, optional, m, d, inside_optional):
                return True
            sub_missing |= m
            sub_denied.extend(d)
        if not inside_optional:
            missing |= sub_missing
            denied.extend(sub_denied)
        return False
    # optional clause: outcome recorded, never blocks, never a denied want
    ok = _eval(expr["optional"], granted, optional, set(), [], True)
    if expr["name"] in optional and optional[expr["name"]] != ok:
        raise CapExprError(f"optional clause {expr['name']!r} evaluated inconsistently")
    optional[expr["name"]] = ok
    return True


def evaluate(expr, granted):
    """Evaluate expr against granted capability names -> Outcome."""
    _validate(expr)
    granted = frozenset(granted)
    for cap in granted:
        if not _CAP_RE.match(cap):
            raise CapExprError(f"invalid granted capability {cap!r}")
    optional, missing, denied = {}, set(), []
    satisfied = _eval(expr, granted, optional, missing, denied, False)
    return Outcome(
        satisfied=satisfied,
        granted=granted,
        missing_required=frozenset() if satisfied else frozenset(missing),
        optional=dict(optional),
        denied_wants=() if satisfied else tuple(sorted(set(denied))),
    )


def optional_granted(outcome, name):
    """RocCap.optional_granted semantics: probe an optional clause.

    Unknown names raise, so a typo cannot silently disable a feature;
    a known-but-absent optional returns False for a clean skip.
    """
    if name not in outcome.optional:
        raise CapExprError(f"unknown optional clause {name!r}")
    return outcome.optional[name]


def cap_state_event(outcome):
    """Deterministic cap_state bootstrap event (participant 0).

    Canonical JSON over sorted granted capabilities and optional
    outcomes; the digest lets journal replay verify the event without
    trusting field order.
    """
    payload = {
        "type": "cap_state",
        "participant": 0,
        "satisfied": outcome.satisfied,
        "granted": sorted(outcome.granted),
        "optional": {k: outcome.optional[k] for k in sorted(outcome.optional)},
        "missing_required": sorted(outcome.missing_required),
    }
    canonical = json.dumps(payload, sort_keys=True, separators=(",", ":"))
    payload["digest"] = hashlib.sha256(canonical.encode()).hexdigest()
    return payload


if __name__ == "__main__":
    demo = {
        "all": [
            {"cap": "net.connect"},
            {"optional": {"cap": "fs.cache"}, "name": "cache"},
        ]
    }
    print(cap_state_event(evaluate(demo, {"net.connect"})))
