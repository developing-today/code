#!/usr/bin/env python3
"""Local paperwork-inbox triage policy core (#22591).

Byte-identical duplicates are shown as such while same-named distinct
files stay separate; filing needs a user-confirmed title and tag and
is reversible from any surface; interrupted imports recover without
overwriting originals; a denied document yields no preview and no
count in shared search; exports carry paths, hashes and metadata and
verify in a clean directory. Extraction stays optional/local; host
wiring stays on #22591.
"""

from __future__ import annotations

import hashlib

UNFILED_EXPORT_DIR = "inbox-unfiled"


def digest(content: bytes) -> str:
    return hashlib.sha256(content).hexdigest()


class Inbox:
    def __init__(self):
        self.docs = {}  # id -> {name, hash, title, tag, filed_to, denied, complete}
        self._next = 1

    def import_doc(self, name, content, denied=False, complete=True):
        doc_id = f"doc-{self._next}"
        self._next += 1
        self.docs[doc_id] = {
            "name": name,
            "hash": digest(content),
            "title": None,
            "tag": None,
            "filed_to": None,
            "denied": denied,
            "complete": complete,
        }
        return doc_id

    def duplicate_groups(self):
        by_hash = {}
        for doc_id, d in self.docs.items():
            by_hash.setdefault(d["hash"], []).append(doc_id)
        return [sorted(ids) for ids in by_hash.values() if len(ids) > 1]

    def confirm(self, doc_id, title, tag):
        if not title or not tag:
            return {"ok": False, "refusal": "title-and-tag-required"}
        self.docs[doc_id].update(title=title, tag=tag)
        return {"ok": True}

    def file(self, doc_id, destination, existing_paths=()):
        d = self.docs[doc_id]
        if not d["complete"]:
            return {"ok": False, "refusal": "import-incomplete"}
        if not d["title"] or not d["tag"]:
            return {"ok": False, "refusal": "unconfirmed"}
        # Export paths are relative, canonical, and cannot overlap the
        # reserved namespace for unfiled originals.
        if (
            not isinstance(destination, str)
            or "\\" in destination
            or "\x00" in destination
            or any(part in ("", ".", "..") for part in destination.split("/"))
            or destination.split("/")[0] == UNFILED_EXPORT_DIR
        ):
            return {"ok": False, "refusal": "invalid-destination"}
        if destination in existing_paths or any(
            other_id != doc_id
            and other["filed_to"] is not None
            and (
                other["filed_to"] == destination
                or destination.startswith(other["filed_to"] + "/")
                or other["filed_to"].startswith(destination + "/")
            )
            for other_id, other in self.docs.items()
        ):
            return {"ok": False, "refusal": "would-overwrite-original"}
        d["filed_to"] = destination
        return {"ok": True}

    def undo_filing(self, doc_id):
        if self.docs[doc_id]["filed_to"] is None:
            return {"ok": False, "refusal": "not-filed"}
        self.docs[doc_id]["filed_to"] = None
        return {"ok": True}

    def recover_interrupted(self):
        """Incomplete imports surface as pending; originals are untouched."""
        return sorted(i for i, d in self.docs.items() if not d["complete"])

    def shared_search(self, query):
        hits = [
            i
            for i, d in self.docs.items()
            if d["complete"]
            and not d["denied"]
            and query.lower() in (d["title"] or d["name"]).lower()
        ]
        return {
            "count": len(hits),
            "previews": [{"id": i, "title": self.docs[i]["title"]} for i in hits],
        }

    def export_manifest(self):
        return [
            {
                "id": i,
                "path": d["filed_to"] or f"{UNFILED_EXPORT_DIR}/{i}",
                "original_name": d["name"],
                "hash": d["hash"],
                "title": d["title"],
                "tag": d["tag"],
            }
            for i, d in sorted(self.docs.items())
            if d["complete"] and not d["denied"]
        ]

    @staticmethod
    def verify_manifest(manifest, files):
        """files: {path: content} in the clean directory."""
        errors = []
        seen_paths = set()
        for entry in manifest:
            path = entry["path"]
            if path in seen_paths:
                errors.append(f"duplicate-path:{path}")
                continue
            seen_paths.add(path)
            content = files.get(path)
            if content is None:
                errors.append(f"missing:{entry['path']}")
            elif digest(content) != entry["hash"]:
                errors.append(f"hash-mismatch:{entry['path']}")
        return errors


def _self_check():
    box = Inbox()
    a = box.import_doc("receipt.txt", b"same")
    box.import_doc("receipt.txt", b"same")
    box.import_doc("receipt.txt", b"different")
    assert box.duplicate_groups() == [[a, "doc-2"]]
    print("paperwork_inbox_policy self-check ok")


if __name__ == "__main__":
    _self_check()
