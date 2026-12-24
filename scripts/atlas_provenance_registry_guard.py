#!/usr/bin/env python3
"""#3125: atlas provenance registry — occurrence/CAS guard core.

Bounded slice: provenance-first invariants. Every chunk records every
place it was found (dedup never silently drops occurrences); imports
are content-addressed or pinned repo@commit:path; multi-DB retrieval
resolves an ID to a file, chunk, or section (including a tar member
via sidecar range fetch); all data is kept — stripping to save space
is refused, and every corpus has both a backup and a plain extract.
"""

from __future__ import annotations

import re

_PIN_RE = re.compile(r"^[^@\s]+@[0-9a-f]{7,40}:.+$")
_HASH_RE = re.compile(r"^[0-9a-f]{32,64}$")


def check_chunk(chunk: dict) -> list[str]:
    findings: list[str] = []
    cid = chunk.get("chunk_id") or "unnamed"
    occurrences = chunk.get("occurrences")
    if not occurrences:
        findings.append(f"{cid}:no-occurrences-recorded")
    else:
        for occ in occurrences:
            if not occ.get("locator") or occ.get("observed_at") is None:
                findings.append(f"{cid}:occurrence-missing-locator-or-time")
                break
            span = occ.get("span")
            if span is not None and not (
                isinstance(span, (list, tuple))
                and len(span) == 2
                and 0 <= span[0] <= span[1]
            ):
                findings.append(f"{cid}:occurrence-bad-span")
                break
    if chunk.get("dedup_dropped_occurrences"):
        findings.append(f"{cid}:dedup-dropped-occurrences")
    return findings


def check_import(record: dict) -> list[str]:
    findings: list[str] = []
    cas = record.get("cas_hash")
    pin = record.get("repo_pin")
    if cas:
        if not _HASH_RE.match(str(cas)):
            findings.append("cas-hash-malformed")
        if not record.get("normal_path"):
            findings.append("cas-registry-missing-normal-path")
    elif pin:
        if not _PIN_RE.match(str(pin)):
            findings.append("repo-pin-malformed")
    else:
        findings.append("import-not-content-addressed-or-pinned")
    return findings


def check_resolution(resolution: dict) -> list[str]:
    findings: list[str] = []
    if resolution.get("kind") not in ("file", "chunk", "section"):
        findings.append("resolution-kind-unknown")
    if not resolution.get("target"):
        findings.append("resolution-target-missing")
    if resolution.get("in_tar") and not (
        resolution.get("sidecar_index") and resolution.get("range_fetch")
    ):
        findings.append("tar-member-without-sidecar-range-fetch")
    if resolution.get("kind") == "section":
        span = resolution.get("span")
        if not (
            isinstance(span, (list, tuple))
            and len(span) == 2
            and 0 <= span[0] < span[1]
        ):
            findings.append("section-span-missing-or-empty")
    return findings


def check_corpus(corpus: dict) -> list[str]:
    findings: list[str] = []
    if corpus.get("strips_data_to_save_space"):
        findings.append("strips-data-to-save-space")
    if not corpus.get("has_backup"):
        findings.append("corpus-missing-backup")
    if not corpus.get("has_plain_extract"):
        findings.append("corpus-missing-plain-extract")
    if corpus.get("zero_chunk_sessions_unexplained"):
        findings.append("zero-chunk-sessions-unexplained")
    return findings


def main() -> int:
    assert (
        check_chunk(
            {
                "chunk_id": "c1",
                "occurrences": [{"locator": "s1", "span": [0, 10], "observed_at": 1}],
            }
        )
        == []
    )
    assert check_import({"cas_hash": "a" * 64, "normal_path": "extracts/x"}) == []
    print("atlas_provenance_registry_guard self-check ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
