#!/usr/bin/env python3
"""Atlas migration inventory audit core (#5670).

Everything Atlas/search/embedder migrates into this repo and the
fleet binary; nothing canonical lives outside. This pure core audits
a migration manifest against the repo tree: each live item names its
in-repo destination, and an outside copy may only be retired once
its destination is verified present -- retiring first and migrating
later is how canonical copies get lost. Historical items are
archive-only and never block.
"""

# (item, destination path or None for absorbed-by-stage, historical)
MANIFEST = [
    ("atlas_search.py", "pkgs/atlas-search", False),
    ("eval3.py+golden-311", "pkgs/atlas-search", False),
    ("embed_pass3.py", None, False),
    ("embed_onnx.py", None, False),
    ("atlas-ingest.py", None, False),
    ("atlas-search wrapper", None, False),
    ("atlas-backup unit", None, False),
    ("snowflake provisioning", None, False),
    ("swap-2026-11-03", None, True),
]


def audit(tree_paths, manifest=MANIFEST):
    """tree_paths: iterable of repo paths. Returns per-item status."""
    paths = set(tree_paths)
    rows = []
    for item, dest, historical in manifest:
        if historical:
            status = "archive"
        elif dest is None:
            status = "absorbed-unverified"
        elif dest in paths or any(p.startswith(dest + "/") for p in paths):
            status = "migrated"
        else:
            status = "missing-destination"
        rows.append(
            {
                "item": item,
                "destination": dest,
                "status": status,
                "retire_outside": status == "migrated",
            }
        )
    return rows


def summary(rows):
    counts = {}
    for r in rows:
        counts[r["status"]] = counts.get(r["status"], 0) + 1
    blocking = [r["item"] for r in rows if r["status"] == "missing-destination"]
    return {
        "counts": counts,
        "blocking": blocking,
        "complete": not blocking
        and all(r["status"] in ("migrated", "archive") for r in rows),
    }
