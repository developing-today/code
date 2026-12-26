#!/usr/bin/env python3
"""Generated provider-registry crosswalk (#22121, IDEA-0069).

Published capability rows are generated from the provider registry
joined to hand-reviewed semantics, never maintained as a second
editable list. Coverage fails on missing semantics, surplus
semantics, duplicate registry rows, or unclassified rows, so the
catalogue cannot drift from the registry. Pure core; host wiring
remains on #22121.
"""

import sys

CLASSIFICATIONS = {"stable", "experimental", "deprecated"}


def crosswalk(registry, semantics):
    """registry: iterable of (provider, capability) rows.
    semantics: dict (provider, capability) -> {classification, summary}.
    Returns (rows, errors); rows is [] whenever errors is non-empty."""
    errors = []
    seen = set()
    for row in registry:
        if row in seen:
            errors.append("duplicate registry row: %r" % (row,))
        seen.add(row)
    for row in sorted(seen):
        sem = semantics.get(row)
        if sem is None:
            errors.append("missing semantics: %r" % (row,))
            continue
        if sem.get("classification") not in CLASSIFICATIONS:
            errors.append("unclassified row: %r" % (row,))
        if not sem.get("summary"):
            errors.append("missing summary: %r" % (row,))
    for row in sorted(semantics):
        if row not in seen:
            errors.append("surplus semantics: %r" % (row,))
    if errors:
        return [], errors
    rows = [
        {
            "provider": p,
            "capability": c,
            "classification": semantics[(p, c)]["classification"],
            "summary": semantics[(p, c)]["summary"],
        }
        for p, c in sorted(seen)
    ]
    return rows, []


def render(rows):
    return "\n".join(
        "| %s | %s | %s | %s |"
        % (r["provider"], r["capability"], r["classification"], r["summary"])
        for r in rows
    )


def _self_check():
    rows, errs = crosswalk(
        [("p", "cap")], {("p", "cap"): {"classification": "stable", "summary": "s"}}
    )
    assert not errs and len(rows) == 1
    assert crosswalk([("p", "cap")], {})[1]
    print("provider_registry_crosswalk self-check ok")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
