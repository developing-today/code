#!/usr/bin/env python3
"""Portable reading-shelf policy core (#22590).

Citations (selector + source revision + optional note) belong to
collections and carry tags independently: removing one collection
keeps the citation in the other, merging tags rewrites every carrier,
revocation removes the source excerpt from new reads and exports, and
the Web Annotation JSON export is bounded and round-trips. Selector /
ambiguity handling stays with #22586; host wiring stays on #22590.
"""

from __future__ import annotations

import copy
import json

MAX_EXPORT_BYTES = 512 * 1024


class Shelf:
    def __init__(self):
        self.citations = {}  # id -> {selector, source_revision, excerpt, note, revoked}
        self.collections = {}  # name -> set(citation_id)
        self.tags = {}  # citation_id -> set(tag)

    def add_citation(self, cid, selector, source_revision, excerpt, note=None):
        if cid in self.citations:
            raise ValueError(f"duplicate citation {cid}")
        self.citations[cid] = {
            "selector": selector,
            "source_revision": source_revision,
            "excerpt": excerpt,
            "note": note,
            "revoked": False,
        }
        self.tags[cid] = set()

    def add_to_collection(self, name, cid):
        if cid not in self.citations:
            raise KeyError(cid)
        self.collections.setdefault(name, set()).add(cid)

    def remove_collection(self, name):
        self.collections.pop(name, None)  # citations and other memberships survive

    def tag(self, cid, tag):
        self.tags[cid].add(tag)

    def merge_tags(self, old, new):
        for cid, tags in self.tags.items():
            if old in tags:
                tags.discard(old)
                tags.add(new)

    def revoke(self, cid):
        c = self.citations[cid]
        c["revoked"] = True
        c["excerpt"] = None  # gone from every new read/export

    def read(self, cid):
        return copy.deepcopy(self.citations[cid])

    def export_web_annotation(self, max_bytes=MAX_EXPORT_BYTES):
        items = []
        for cid, c in sorted(self.citations.items()):
            body = {"type": "TextualBody", "value": c["note"]} if c["note"] else None
            target = {"source": c["source_revision"], "selector": c["selector"]}
            if not c["revoked"] and c["excerpt"] is not None:
                target["excerpt"] = c["excerpt"]
            items.append(
                {
                    "id": cid,
                    "type": "Annotation",
                    "body": body,
                    "target": target,
                    "collections": sorted(
                        n for n, m in self.collections.items() if cid in m
                    ),
                    "tags": sorted(self.tags[cid]),
                }
            )
        blob = json.dumps(
            {"type": "AnnotationCollection", "items": items},
            ensure_ascii=False,
            sort_keys=True,
        )
        if len(blob.encode()) > max_bytes:
            raise ValueError("export-bound-exceeded")
        return blob

    @classmethod
    def import_web_annotation(cls, blob):
        data = json.loads(blob)
        shelf = cls()
        for it in data["items"]:
            t = it["target"]
            shelf.add_citation(
                it["id"],
                t["selector"],
                t["source"],
                t.get("excerpt"),
                note=(it["body"] or {}).get("value"),
            )
            if "excerpt" not in t:
                shelf.citations[it["id"]]["revoked"] = True
            for name in it["collections"]:
                shelf.add_to_collection(name, it["id"])
            for tag in it["tags"]:
                shelf.tag(it["id"], tag)
        return shelf

    def snapshot(self):
        return {
            "citations": copy.deepcopy(self.citations),
            "collections": {k: sorted(v) for k, v in self.collections.items()},
            "tags": {k: sorted(v) for k, v in self.tags.items()},
        }

    @classmethod
    def restore(cls, snap):
        shelf = cls()
        shelf.citations = copy.deepcopy(snap["citations"])
        shelf.collections = {k: set(v) for k, v in snap["collections"].items()}
        shelf.tags = {k: set(v) for k, v in snap["tags"].items()}
        return shelf


def _self_check():
    s = Shelf()
    s.add_citation("c1", {"exact": "passage"}, "src@r1", "passage text")
    s.add_to_collection("a", "c1")
    s.add_to_collection("b", "c1")
    s.remove_collection("a")
    assert "c1" in s.collections["b"]
    print("reading_shelf_policy self-check ok")


if __name__ == "__main__":
    _self_check()
