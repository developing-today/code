#!/usr/bin/env python3
"""GraphQL AST DoS caps + capability filtering core (#21451).

Pure, host-independent pre-execution policy for the optional
feature-gated id-graphql read/subscription adapter: a parsed query
document (nested dicts) is judged before any resolver runs. Static
caps bound depth, total fields, aliases, directives and fragment
spreads; fragment cycles are refused; subscriptions carry exactly
one root field; and every selected field must be inside the
querier's capability set, with a refusal that does not distinguish
"field exists but is not yours" from "no such field".
"""

from __future__ import annotations

MAX_DEPTH = 12
MAX_FIELDS = 200
MAX_ALIASES = 50
MAX_DIRECTIVES = 20
MAX_FRAGMENT_SPREADS = 30
OPERATIONS = {"query", "subscription"}


class GraphqlCapError(ValueError):
    pass


def _walk(selection, depth, stats, fragments, seen_fragments):
    if depth > MAX_DEPTH:
        raise GraphqlCapError(f"selection depth exceeds {MAX_DEPTH}")
    if not isinstance(selection, list) or not selection:
        raise GraphqlCapError("selection set must be a non-empty list")
    fields = []
    for node in selection:
        if not isinstance(node, dict):
            raise GraphqlCapError("selection node must be an object")
        kind = node.get("kind")
        if kind == "fragment_spread":
            name = node.get("name")
            if name in seen_fragments:
                raise GraphqlCapError(f"fragment cycle through {name!r}")
            if name not in fragments:
                raise GraphqlCapError(f"unknown fragment {name!r}")
            stats["spreads"] += 1
            if stats["spreads"] > MAX_FRAGMENT_SPREADS:
                raise GraphqlCapError("too many fragment spreads")
            fields += _walk(
                fragments[name], depth + 1, stats, fragments, seen_fragments | {name}
            )
            continue
        if kind != "field":
            raise GraphqlCapError(f"unsupported selection kind {kind!r}")
        name = node.get("name")
        if not isinstance(name, str) or not name:
            raise GraphqlCapError("field name required")
        stats["fields"] += 1
        if stats["fields"] > MAX_FIELDS:
            raise GraphqlCapError(f"field count exceeds {MAX_FIELDS}")
        if node.get("alias"):
            stats["aliases"] += 1
            if stats["aliases"] > MAX_ALIASES:
                raise GraphqlCapError(f"alias count exceeds {MAX_ALIASES}")
        directives = node.get("directives") or []
        if not isinstance(directives, list):
            raise GraphqlCapError("directives must be a list")
        stats["directives"] += len(directives)
        if stats["directives"] > MAX_DIRECTIVES:
            raise GraphqlCapError(f"directive count exceeds {MAX_DIRECTIVES}")
        fields.append(name)
        children = node.get("selection")
        if children is not None:
            fields += _walk(children, depth + 1, stats, fragments, seen_fragments)
    return fields


def admit(document, capability_fields):
    """Return an admission plan or raise GraphqlCapError.

    ``document``: {"operation": "query"|"subscription",
    "selection": [...], "fragments": {name: [...]}}.
    ``capability_fields``: iterable of field names the querier's
    capability may read. Mutations are refused: this adapter is
    read/subscription only.
    """
    if not isinstance(document, dict):
        raise GraphqlCapError("document must be an object")
    operation = document.get("operation")
    if operation not in OPERATIONS:
        raise GraphqlCapError(
            f"operation {operation!r} refused: read/subscription only"
        )
    fragments = document.get("fragments") or {}
    if not isinstance(fragments, dict):
        raise GraphqlCapError("fragments must be an object")
    stats = {"fields": 0, "aliases": 0, "directives": 0, "spreads": 0}
    fields = _walk(document.get("selection"), 1, stats, fragments, set())
    if operation == "subscription":
        roots = [
            n
            for n in document["selection"]
            if isinstance(n, dict) and n.get("kind") == "field"
        ]
        if len(roots) != 1 or len(document["selection"]) != 1:
            raise GraphqlCapError("subscription must have exactly one root field")
    allowed = set(capability_fields)
    outside = sorted(set(fields) - allowed)
    if outside:
        # One indistinguishable refusal: never confirm whether a
        # field exists outside the querier's capability.
        raise GraphqlCapError("selection outside querier capability")
    return {
        "operation": operation,
        "fields": fields,
        "stats": stats,
        "capability_filtered": True,
    }


def self_check():
    doc = {
        "operation": "query",
        "selection": [
            {
                "kind": "field",
                "name": "world",
                "selection": [{"kind": "field", "name": "title"}],
            }
        ],
    }
    plan = admit(doc, {"world", "title"})
    assert plan["fields"] == ["world", "title"]
    try:
        admit(doc, {"world"})
    except GraphqlCapError:
        pass
    else:
        raise AssertionError("capability escape admitted")
    print("graphql_ast_caps self-check ok")


if __name__ == "__main__":
    self_check()
