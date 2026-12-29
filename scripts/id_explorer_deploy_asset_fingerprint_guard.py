#!/usr/bin/env python3
"""id-explorer deploy asset-fingerprint guard (#30740).

Deployed assets are safe to cache immutably only when the filename
carries the content hash: hashed assets embed their hash, index.html
is never immutable, every index-referenced asset is hashed, and
unreferenced hashed assets from a previous deploy are named as stale
instead of lingering.
"""

from __future__ import annotations

import sys


def validate_assets(assets: list) -> list[str]:
    errors: list[str] = []
    if not assets:
        errors.append("no deploy assets reported")
    seen = set()
    for a in assets:
        path = (a.get("path") or "").strip()
        if not path:
            errors.append("deploy asset without path")
            continue
        if path in seen:
            errors.append(f"duplicate asset {path}")
        seen.add(path)
        digest = a.get("content_hash") or ""
        hashed = bool(digest) and digest[:8] in path
        cache = a.get("cache_control") or ""
        if "immutable" in cache and not hashed:
            errors.append(f"asset {path} immutable without content hash in filename")
        if path.endswith("index.html") and "immutable" in cache:
            errors.append("index.html must never be immutable")
        if a.get("referenced_by_index") and not hashed:
            errors.append(f"index-referenced asset {path} is not fingerprinted")
        if hashed and not a.get("referenced_by_index"):
            errors.append(f"stale hashed asset {path} not referenced by index")
        if not digest:
            errors.append(f"asset {path} without content_hash")
    return errors


def main() -> int:
    assets = [
        {
            "path": "index.html",
            "content_hash": "c" * 64,
            "cache_control": "no-cache",
            "referenced_by_index": False,
        },
        {
            "path": "assets/app-abcdef01.js",
            "content_hash": "abcdef01" + "d" * 56,
            "cache_control": "public, max-age=31536000, immutable",
            "referenced_by_index": True,
        },
    ]
    errs = validate_assets(assets)
    print("id_explorer_deploy_asset_fingerprint_guard self-check:", errs or "ok")
    return 1 if errs else 0


if __name__ == "__main__":
    sys.exit(main())
