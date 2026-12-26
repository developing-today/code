#!/usr/bin/env python3
"""Roc catalogue consumer-example guard (code#26105).

Catalogue discovery is not runtime conformance: a package in the
extraction catalogue needs a working consumer example whose imports
resolve to that package, and a conformance claim needs a pinned
verification run behind it. Inventory rows without examples, orphan
examples, unresolved example imports, and unpinned conformance claims
are findings.
"""

import json
import sys


def evaluate(packages):
    findings = []
    seen = set()
    for pkg in packages:
        name = pkg.get("name", "")
        if not name:
            findings.append("unnamed package record")
            continue
        if name in seen:
            findings.append(f"{name}: duplicate catalogue record")
        seen.add(name)
        in_inventory = bool(pkg.get("in_inventory"))
        example = pkg.get("example_path")
        if in_inventory and not example:
            findings.append(f"{name}: in inventory without a consumer example")
        if example and not in_inventory:
            findings.append(f"{name}: consumer example without inventory row")
        for imp in pkg.get("example_imports") or []:
            if imp != name and not imp.startswith(name + "."):
                findings.append(
                    f"{name}: example import {imp} does not resolve to package"
                )
        if pkg.get("conformance_claim") and not pkg.get("verified_run"):
            findings.append(
                f"{name}: conformance claimed without a pinned verification run"
            )
        if pkg.get("verified_run") and not example:
            findings.append(f"{name}: verification run recorded without an example")
    return findings


def _self_check():
    good = [
        {
            "name": "id-cards",
            "in_inventory": True,
            "example_path": "examples/cards-consumer/main.roc",
            "example_imports": ["id-cards.Cards"],
            "conformance_claim": True,
            "verified_run": "51646238130",
        }
    ]
    assert evaluate(good) == []
    assert evaluate([dict(good[0], verified_run=None)])
    print("roc_catalogue_example_guard self-check ok")


if __name__ == "__main__":
    if "--self-check" in sys.argv:
        _self_check()
    else:
        print(json.dumps(evaluate(json.load(sys.stdin))))
