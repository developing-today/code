#!/usr/bin/env python3
"""Notion importer policy core (#6513, design #6436).

Pure policy both readers (API path B primary, export-bundle path A
fallback) normalize into: intermediate representation with stable
identity, dedupe so a repeat import of an unchanged workspace is
0 creates / 0 updates (A3), link rewriting into imported objects,
a fidelity/loss manifest naming everything dropped, and
read-authority resolution object -> user default -> server config
-> public with no ID grants created from Notion sharing (A7).
Two-way sync, database views, and formula re-execution are v1
non-goals and are refused, not silently approximated.
"""
from __future__ import annotations
import hashlib, json

NON_GOALS = ("two-way-sync", "database-views", "formula-reexecution")
AUTHORITY_ORDER = ("object", "user-default", "server-config", "public")


class ImportError_(ValueError):
    pass


def to_ir(page):
    """Normalize one Notion page (either reader's shape) to IR.
    Identity is the Notion id; provenance and raw are preserved."""
    if not isinstance(page, dict) or not page.get("id"):
        raise ImportError_("page without id cannot be imported")
    return {"source_id": page["id"], "title": page.get("title", ""),
            "blocks": list(page.get("blocks", [])),
            "links": list(page.get("links", [])),
            "provenance": {"source": "notion",
                           "reader": page.get("reader", "api")},
            "raw": page.get("raw")}


def plan_import(existing, incoming):
    """Diff IR against existing {source_id: digest}. Unchanged
    workspace -> 0 creates / 0 updates."""
    creates, updates, unchanged = [], [], []
    for item in incoming:
        sid = item["source_id"]
        digest = hashlib.sha256(json.dumps([item["title"], item["blocks"]]).encode()).hexdigest()
        if sid not in existing:
            creates.append(sid)
        elif existing[sid] != digest:
            updates.append(sid)
        else:
            unchanged.append(sid)
    return {"creates": creates, "updates": updates,
            "unchanged": unchanged}


def rewrite_links(item, id_map):
    """Links to imported pages become internal refs; links outside
    the import stay external and are named in the loss manifest."""
    rewritten, external = [], []
    for link in item["links"]:
        if link in id_map:
            rewritten.append({"ref": id_map[link]})
        else:
            external.append(link)
    return {"links": rewritten, "external": external}


def fidelity_manifest(items, dropped):
    """Every dropped feature is named with its page; an unnamed
    drop is a fidelity-report failure."""
    for entry in dropped:
        if not entry.get("page") or not entry.get("feature"):
            raise ImportError_("dropped feature must name page+feature")
    named = [{**e, "reason": "v1 non-goal"} if e["feature"] in NON_GOALS
             else dict(e) for e in dropped]
    return {"pages": len(items), "dropped": named,
            "lossless": not dropped}


def resolve_read_authority(object_rule=None, user_default=None,
                           server_config=None, notion_sharing=None):
    """First set rule in AUTHORITY_ORDER wins. Notion sharing never
    creates an ID grant in v1, so it is ignored by construction."""
    for name, rule in (("object", object_rule),
                       ("user-default", user_default),
                       ("server-config", server_config)):
        if rule:
            return {"rule": rule, "from": name, "grants_created": 0}
    return {"rule": "public", "from": "public", "grants_created": 0}


def refuse_non_goal(feature):
    if feature in NON_GOALS:
        raise ImportError_(f"{feature} is a v1 non-goal (#6436)")
    return feature


def _self_check():
    item = to_ir({"id": "p1", "title": "T", "blocks": ["a"]})
    digest = hashlib.sha256(json.dumps(["T", ["a"]]).encode()).hexdigest()
    plan = plan_import({"p1": digest}, [item])
    assert plan["creates"] == [] and plan["updates"] == []
    assert resolve_read_authority(notion_sharing="anyone")["rule"] == "public"
    print("notion_import_policy self-check ok")


if __name__ == "__main__":
    _self_check()
