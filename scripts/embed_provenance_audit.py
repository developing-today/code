#!/usr/bin/env python3
"""Embed provenance/path audit classifier (#6029).

Pure core for auditing existing embeds against the marking standard:
git content carries `repo@hash:path`, everything else carries a
source-system mark `system@machine@date`. Classifies each record into
a defect class and produces counts plus a repair-ordered defect list.
The corpus scan itself is host work; this is the judging core.
"""

from __future__ import annotations

import re
from collections import Counter
from dataclasses import dataclass

GIT_MARK_RE = re.compile(r"^([A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+)@([0-9a-f]{7,40}):(.+)$")
SYSTEM_MARK_RE = re.compile(
    r"^([A-Za-z0-9_.-]+)@([A-Za-z0-9_.-]+)@(\d{4}-\d{2}-\d{2})$"
)

OK_GIT = "ok-git"
OK_SYSTEM = "ok-system"
MISSING = "missing-mark"
MALFORMED = "malformed-mark"
PATH_ESCAPE = "path-escapes-repo"
SHORT_HASH = "hash-too-short"
WRONG_KIND = "wrong-mark-kind"


@dataclass(frozen=True)
class Embed:
    chunk_id: str
    origin_mark: str | None
    source_kind: str  # "git" or "system"


def classify(embed: Embed) -> str:
    mark = (embed.origin_mark or "").strip()
    if not mark:
        return MISSING
    git = GIT_MARK_RE.match(mark)
    system = SYSTEM_MARK_RE.match(mark)
    if embed.source_kind == "git":
        if system and not git:
            return WRONG_KIND
        if not git:
            # A git-looking mark whose hash failed the length/hex rule.
            if re.match(r"^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+@[^:]+:.+$", mark):
                return SHORT_HASH
            return MALFORMED
        path = git[3]
        if path.startswith("/") or ".." in path.split("/"):
            return PATH_ESCAPE
        return OK_GIT
    if embed.source_kind == "system":
        if git:
            return WRONG_KIND
        if not system:
            return MALFORMED
        return OK_SYSTEM
    return MALFORMED


# Repair order: unmarked first (no provenance at all), then escapes and
# wrong-kind (actively misleading), then malformed/short-hash.
REPAIR_ORDER = [MISSING, PATH_ESCAPE, WRONG_KIND, MALFORMED, SHORT_HASH]


def audit(embeds: list[Embed]) -> dict:
    counts = Counter(classify(e) for e in embeds)
    defects = [e for e in embeds if classify(e) not in (OK_GIT, OK_SYSTEM)]
    defects.sort(key=lambda e: (REPAIR_ORDER.index(classify(e)), e.chunk_id))
    total = len(embeds)
    ok = counts[OK_GIT] + counts[OK_SYSTEM]
    return {
        "total": total,
        "ok": ok,
        "ok_fraction": (ok / total) if total else 1.0,
        "counts": dict(counts),
        "defect_ids": [e.chunk_id for e in defects],
    }


def main() -> int:
    embeds = [
        Embed("a", "developing-today/code@abc1234:scripts/x.py", "git"),
        Embed("b", "restic@amd-6@2026-11-24", "system"),
        Embed("c", None, "git"),
        Embed("d", "developing-today/code@abc1234:../secret", "git"),
        Embed("e", "restic@amd-6@2026-11-24", "git"),
        Embed("f", "garbage", "system"),
    ]
    result = audit(embeds)
    assert result["total"] == 6 and result["ok"] == 2
    assert result["defect_ids"] == ["c", "d", "e", "f"]
    assert audit([])["ok_fraction"] == 1.0
    print("embed_provenance_audit self-check ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
