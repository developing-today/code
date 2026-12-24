#!/usr/bin/env python3
"""Bounded stratified Datalog evaluator core (#21524).

Pure, deterministic evaluation of stratified Datalog rules over base
relations that the caller has already capability-filtered.  Negation is
only allowed over predicates in strictly lower strata.  Every resource
bound (strata, derivation hops, derived tuples, evaluation steps) is a
hard cap: exceeding one raises DatalogCapExceeded instead of silently
truncating, so a caller can never mistake a partial closure for a
complete one.  Compilation onto GraphQueryIR and graph wiring stay with
the umbrella issue; this module is the standalone semantic core.
"""

from dataclasses import dataclass


class DatalogError(ValueError):
    """Malformed or unsafe rule set."""


class DatalogCapExceeded(DatalogError):
    """A named resource cap would be exceeded; nothing is truncated."""

    def __init__(self, cap, limit):
        super().__init__(f"datalog cap exceeded: {cap} (limit {limit})")
        self.cap = cap
        self.limit = limit


@dataclass(frozen=True)
class Atom:
    pred: str
    terms: tuple
    negated: bool = False


@dataclass(frozen=True)
class Rule:
    head: Atom
    body: tuple


@dataclass(frozen=True)
class Caps:
    max_strata: int = 16
    max_hops: int = 64
    max_derived_tuples: int = 100_000
    max_steps: int = 1_000_000


def _is_var(term):
    return isinstance(term, str) and term.startswith("?")


def _validate(rules, base):
    for rule in rules:
        if rule.head.negated:
            raise DatalogError("rule head cannot be negated")
        if not rule.body:
            raise DatalogError(f"rule for {rule.head.pred} has empty body")
        positive_vars = set()
        for atom in rule.body:
            if not atom.negated:
                positive_vars.update(t for t in atom.terms if _is_var(t))
        for term in rule.head.terms:
            if _is_var(term) and term not in positive_vars:
                raise DatalogError(
                    f"unsafe head variable {term} in {rule.head.pred}")
        for atom in rule.body:
            if atom.negated:
                for term in atom.terms:
                    if _is_var(term) and term not in positive_vars:
                        raise DatalogError(
                            f"unsafe negated variable {term} in {atom.pred}")
    arities = {}
    for pred, tuples in base.items():
        for tup in tuples:
            arities.setdefault(pred, len(tup))
            if arities[pred] != len(tup):
                raise DatalogError(f"arity mismatch in base {pred}")
    for rule in rules:
        for atom in (rule.head,) + rule.body:
            arities.setdefault(atom.pred, len(atom.terms))
            if arities[atom.pred] != len(atom.terms):
                raise DatalogError(f"arity mismatch for {atom.pred}")
    return arities


def assign_strata(rules, base_preds=()):
    """Least stratum assignment, or DatalogError if unstratified.

    Positive dependencies may stay in the same stratum (recursion);
    negated dependencies must be strictly lower.  A cycle through a
    negated edge makes the constraints unsatisfiable, detected when
    relaxation keeps raising strata past the predicate count.
    """
    preds = set(base_preds)
    for rule in rules:
        preds.add(rule.head.pred)
        preds.update(a.pred for a in rule.body)
    stratum = {p: 0 for p in preds}
    for _ in range(len(preds) + 1):
        changed = False
        for rule in rules:
            for atom in rule.body:
                need = stratum[atom.pred] + (1 if atom.negated else 0)
                if stratum[rule.head.pred] < need:
                    stratum[rule.head.pred] = need
                    changed = True
        if not changed:
            return stratum
    raise DatalogError("unstratified: cycle through negation")


def _match(atom, tup, binding):
    out = dict(binding)
    for term, value in zip(atom.terms, tup):
        if _is_var(term):
            if term in out and out[term] != value:
                return None
            out[term] = value
        elif term != value:
            return None
    return out


def evaluate(base, rules, caps=Caps()):
    """Evaluate rules over base relations.

    base: {pred: iterable of tuples} (already capability-filtered).
    Returns (relations, stats) where relations maps every predicate to
    a frozenset of tuples.  Raises DatalogCapExceeded on any cap.
    """
    base = {p: set(map(tuple, ts)) for p, ts in base.items()}
    _validate(rules, base)
    strata = assign_strata(rules, base.keys())
    n_strata = (max(strata.values()) + 1) if strata else 0
    if n_strata > caps.max_strata:
        raise DatalogCapExceeded("max_strata", caps.max_strata)
    relations = {p: set(ts) for p, ts in base.items()}
    for rule in rules:
        relations.setdefault(rule.head.pred, set())
        for atom in rule.body:
            relations.setdefault(atom.pred, set())
    depth = {}
    for pred, tuples in relations.items():
        for tup in tuples:
            depth[(pred, tup)] = 0
    derived = 0
    steps = 0
    rules_by_stratum = {}
    for rule in rules:
        rules_by_stratum.setdefault(strata[rule.head.pred], []).append(rule)
    for level in sorted(rules_by_stratum):
        changed = True
        while changed:
            changed = False
            for rule in rules_by_stratum[level]:
                positives = [a for a in rule.body if not a.negated]
                negatives = [a for a in rule.body if a.negated]
                bindings = [({}, 0)]
                for atom in positives:
                    nxt = []
                    for binding, d in bindings:
                        for tup in relations[atom.pred]:
                            steps += 1
                            if steps > caps.max_steps:
                                raise DatalogCapExceeded(
                                    "max_steps", caps.max_steps)
                            merged = _match(atom, tup, binding)
                            if merged is not None:
                                nxt.append(
                                    (merged, max(d, depth[(atom.pred, tup)])))
                    bindings = nxt
                    if not bindings:
                        break
                for binding, d in bindings:
                    blocked = False
                    for atom in negatives:
                        probe = tuple(
                            binding[t] if _is_var(t) else t
                            for t in atom.terms)
                        if probe in relations[atom.pred]:
                            blocked = True
                            break
                    if blocked:
                        continue
                    head_tup = tuple(
                        binding[t] if _is_var(t) else t
                        for t in rule.head.terms)
                    key = (rule.head.pred, head_tup)
                    if head_tup in relations[rule.head.pred]:
                        continue
                    if d + 1 > caps.max_hops:
                        raise DatalogCapExceeded("max_hops", caps.max_hops)
                    derived += 1
                    if derived > caps.max_derived_tuples:
                        raise DatalogCapExceeded(
                            "max_derived_tuples", caps.max_derived_tuples)
                    relations[rule.head.pred].add(head_tup)
                    depth[key] = d + 1
                    changed = True
    stats = {"strata": n_strata, "derived_tuples": derived, "steps": steps}
    return {p: frozenset(ts) for p, ts in relations.items()}, stats


if __name__ == "__main__":
    demo_base = {"edge": {("a", "b"), ("b", "c")}}
    demo_rules = [
        Rule(Atom("reach", ("?x", "?y")), (Atom("edge", ("?x", "?y")),)),
        Rule(Atom("reach", ("?x", "?z")),
             (Atom("edge", ("?x", "?y")), Atom("reach", ("?y", "?z")))),
    ]
    result, info = evaluate(demo_base, demo_rules)
    print(sorted(result["reach"]), info)
