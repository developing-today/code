#!/usr/bin/env python3
"""Atlas batch dedup scoring/merging candidates (#37138, lane 4).

After-the-fact dedup over Atlas chunks, deterministic and free: no
hosted model, no GCP spend. Workers AI is deliberately not needed --
exact/normalized hashing plus word-shingle Jaccard/containment score
near-duplicates locally, and secret-tier text never leaves the seat.

Keep-all rule (book/design/automatic-ingest.md): only byte-identical
duplicates are cleaned, and deduplication must never drop provenance.
So a "merge" decision here is a link (canonical_id <- duplicate_id,
occurrences preserved), never a delete. Near-duplicates are queued
for review, not merged.

Decisions, by score:
- merge_link: identical content_hash, or identical normalized text
  (NFC, casefold, whitespace/punctuation collapsed) -- score 1.0.
- queue_review: shingle Jaccard >= 0.85 or containment >= 0.95.
- distinct: everything else; counted, not recorded per pair.

Input: JSONL, one chunk per line:
  {"id", "content_hash", "text", "sensitivity", optional "store"}
Output: JSONL decisions (one per candidate pair) plus a JSON report
on stdout. The ledger (--ledger PATH) is append-only JSONL keyed by
(scorer_version, canonical_id, duplicate_id); reruns over the same
batch record zero new decisions, so the batch is idempotent and a
cursor-driven loop can run it constantly over new data.

Operator-script argument contract (#3352): the whole command line is
declared below and parsed strictly before any file write.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
import unicodedata
from collections import defaultdict
from datetime import datetime, timezone
from pathlib import Path

SCORER_VERSION = "dedup-v1"
SHINGLE_SIZE = 5
JACCARD_QUEUE = 0.85
CONTAINMENT_QUEUE = 0.95
# Blocking: exact/normalized hash groups, plus bottom-k sketch
# (the k smallest shingle hashes) shared-key blocking. Scoring every
# pair that shares any shingle is quadratic on boilerplate-heavy
# corpora (measured: 30k real chunks did not finish); a near-duplicate
# at Jaccard/containment >= 0.85 shares its bottom-k sketch keys with
# overwhelming probability, and exact identity never relies on it.
SKETCH_K = 4
MAX_BLOCK_DF = 100
SECRET_TIERS = {"secret", "sensitive", "secret-bearing", "local-only"}
# Skip-by-default is an allowlist (lane-8 audit): excluded_personal_life
# is ineligible in every context and unknown/NULL sensitivity is never
# scored unless --allow-secret-tier is passed explicitly.
ELIGIBLE_TIERS = {"shareable", "personal", "public", "internal"}
_WORD = re.compile(r"[a-z0-9]+")


def normalize(text: str) -> str:
    """Canonical form for normalized-identity: NFC, casefold, words only."""
    return " ".join(_WORD.findall(unicodedata.normalize("NFC", text).casefold()))


def normalized_hash(text: str) -> str:
    return hashlib.sha256(normalize(text).encode()).hexdigest()


def shingles(text: str) -> set[tuple[str, ...]]:
    words = normalize(text).split()
    if len(words) < SHINGLE_SIZE:
        return {tuple(words)} if words else set()
    return {
        tuple(words[i : i + SHINGLE_SIZE]) for i in range(len(words) - SHINGLE_SIZE + 1)
    }


def score_pair(a: dict, b: dict) -> tuple[float, float]:
    """(jaccard, containment) over word shingles. Oracle: set algebra."""
    sa, sb = a["_shingles"], b["_shingles"]
    if not sa or not sb:
        return 0.0, 0.0
    inter = len(sa & sb)
    return inter / len(sa | sb), inter / min(len(sa), len(sb))


def candidate_pairs(records: list[dict]) -> set[tuple[int, int]]:
    """Blocking by exact hash, normalized hash, and rare shared shingles."""
    pairs: set[tuple[int, int]] = set()

    def add_group(idxs: list[int]) -> None:
        for i in range(len(idxs)):
            for j in range(i + 1, len(idxs)):
                pairs.add((idxs[i], idxs[j]))

    def add_star(idxs: list[int]) -> None:
        # Identity groups merge onto one canonical; all-pairs is
        # quadratic on boilerplate ("ok", tool stubs) and adds nothing.
        for j in idxs[1:]:
            pairs.add((idxs[0], j))

    by_hash: dict[str, list[int]] = defaultdict(list)
    by_norm: dict[str, list[int]] = defaultdict(list)
    by_sketch: dict[int, list[int]] = defaultdict(list)
    for idx, r in enumerate(records):
        if r.get("content_hash"):
            by_hash[r["content_hash"]].append(idx)
        if r["_norm"]:
            by_norm[r["_norm_hash"]].append(idx)
        # hash() is per-process randomized; sketch keys only need
        # within-batch consistency, and sha256 per shingle dominated
        # runtime on real chunks (10M hashes per 30k batch).
        sketch = sorted(r["_shingles"])[:SKETCH_K]
        for key in sketch:
            by_sketch[key].append(idx)
    for group in list(by_hash.values()) + list(by_norm.values()):
        if len(group) > 1:
            add_star(group)
    for idxs in by_sketch.values():
        if 1 < len(idxs) <= MAX_BLOCK_DF:
            add_group(idxs)
    return pairs


def decide(records: list[dict]) -> tuple[list[dict], dict]:
    """Score candidate pairs, cluster, return (decisions, counts).

    Qualifying pairs are union-find clustered and recorded star-style:
    one decision per non-canonical member, canonical = lowest id in
    the component. Pairwise recording explodes on real Atlas data
    (22,558 qualifying pairs among the first 3,000 content chunks);
    the cluster is the merge candidate, pairs are just evidence.
    """
    word_ids: dict[str, int] = {}
    for r in records:
        text = r.get("text") or ""
        r["_norm"] = normalize(text)
        r["_norm_hash"] = (
            hashlib.sha256(r["_norm"].encode()).hexdigest() if r["_norm"] else ""
        )
        # Int-hashed shingles over batch-interned word ids: tuple-set
        # intersection dominated runtime (14s of 20s profiled on 1k
        # real chunks), and interned ids keep the sketch deterministic
        # for a given input order (hash() randomization did not).
        ids = [word_ids.setdefault(w, len(word_ids) + 1) for w in r["_norm"].split()]
        if len(ids) >= SHINGLE_SIZE:
            r["_shingles"] = {
                (
                    (((ids[i] * 1000003) ^ ids[i + 1]) * 1000003 ^ ids[i + 2]) * 1000003
                    ^ ids[i + 3]
                )
                * 1000003
                ^ ids[i + 4]
                for i in range(len(ids) - SHINGLE_SIZE + 1)
            }
        else:
            r["_shingles"] = {tuple(ids).__hash__() & ((1 << 62) - 1)} if ids else set()
    counts = {
        "merge_link": 0,
        "queue_review": 0,
        "distinct_pairs": 0,
        "qualifying_pairs": 0,
        "clusters": 0,
    }
    # union-find per decision class; best evidence per member
    parent: dict[str, dict[int, int]] = {"merge_link": {}, "queue_review": {}}
    best: dict[str, dict[int, tuple]] = {"merge_link": {}, "queue_review": {}}

    def find(cls: str, x: int) -> int:
        parent[cls].setdefault(x, x)
        while parent[cls][x] != x:
            parent[cls][x] = parent[cls][parent[cls][x]]
            x = parent[cls][x]
        return x

    def union(cls: str, a: int, b: int, evidence: tuple) -> None:
        ra, rb = find(cls, a), find(cls, b)
        if ra != rb:
            parent[cls][max(ra, rb)] = min(ra, rb)
        for member in (a, b):
            if evidence[0] > best[cls].get(member, (0.0,))[0]:
                best[cls][member] = evidence

    for i, j in candidate_pairs(records):
        a, b = records[i], records[j]
        exact = bool(a.get("content_hash")) and a["content_hash"] == b.get(
            "content_hash"
        )
        norm_identical = bool(a["_norm"]) and a["_norm_hash"] == b["_norm_hash"]
        if exact or norm_identical:
            counts["qualifying_pairs"] += 1
            reason = "exact_content_hash" if exact else "normalized_identical"
            union("merge_link", i, j, (1.0, 1.0, 1.0, reason))
            continue
        sa, sb = len(a["_shingles"]), len(b["_shingles"])
        if not sa or not sb or min(sa, sb) / max(sa, sb) < 0.5:
            counts["distinct_pairs"] += 1
            continue
        jaccard, containment = score_pair(a, b)
        if jaccard >= JACCARD_QUEUE or containment >= CONTAINMENT_QUEUE:
            counts["qualifying_pairs"] += 1
            union(
                "queue_review",
                i,
                j,
                (
                    round(max(jaccard, containment), 6),
                    round(jaccard, 6),
                    round(containment, 6),
                    "near_duplicate_shingles",
                ),
            )
        else:
            counts["distinct_pairs"] += 1

    decisions: list[dict] = []
    merged_members: set[int] = set()
    for cls in ("merge_link", "queue_review"):
        components: dict[int, list[int]] = defaultdict(list)
        for member in list(parent[cls]):
            components[find(cls, member)].append(member)
        for members in components.values():
            if len(members) < 2:
                continue
            counts["clusters"] += 1
            members.sort(key=lambda m: str(records[m]["id"]))
            canonical = records[members[0]]
            for m in members[1:]:
                if cls == "queue_review" and m in merged_members:
                    continue  # merge decision already covers this chunk
                score, jaccard, containment, reason = best[cls][m]
                counts[cls] += 1
                if cls == "merge_link":
                    merged_members.add(m)
                decisions.append(
                    {
                        "scorer_version": SCORER_VERSION,
                        "canonical_id": canonical["id"],
                        "duplicate_id": records[m]["id"],
                        "decision": cls,
                        "reason": reason,
                        "score": score,
                        "jaccard": jaccard,
                        "containment": containment,
                        "canonical_hash": canonical.get("content_hash"),
                        "duplicate_hash": records[m].get("content_hash"),
                        "store": canonical.get("store"),
                        "cluster_size": len(members),
                    }
                )
    decisions.sort(key=lambda d: (str(d["canonical_id"]), str(d["duplicate_id"])))
    return decisions, counts


def load_ledger_keys(path: Path | None) -> set[tuple[str, str, str]]:
    if not path or not path.exists():
        return set()
    keys = set()
    for line in path.read_text().splitlines():
        if line.strip():
            d = json.loads(line)
            keys.add(
                (d["scorer_version"], str(d["canonical_id"]), str(d["duplicate_id"]))
            )
    return keys


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--input", required=True, help="JSONL chunks in")
    parser.add_argument("--output", required=True, help="JSONL new decisions out")
    parser.add_argument(
        "--ledger", help="append-only decision ledger JSONL (idempotency)"
    )
    parser.add_argument(
        "--allow-secret-tier",
        action="store_true",
        help="score secret-tier records too (deterministic/local only; "
        "default: skipped and counted, never sent anywhere)",
    )
    args = parser.parse_args(argv)

    records, skipped_secret, skipped_empty = [], 0, 0
    for line in Path(args.input).read_text().splitlines():
        if not line.strip():
            continue
        r = json.loads(line)
        if (
            str(r.get("sensitivity", "")).lower() not in ELIGIBLE_TIERS
            and not args.allow_secret_tier
        ):
            skipped_secret += 1
        elif not str(r.get("text", "")).strip():
            skipped_empty += 1
        else:
            records.append(r)

    decisions, counts = decide(records)
    seen = load_ledger_keys(Path(args.ledger) if args.ledger else None)
    new = [
        d
        for d in decisions
        if (d["scorer_version"], str(d["canonical_id"]), str(d["duplicate_id"]))
        not in seen
    ]
    stamp = datetime.now(timezone.utc).isoformat(timespec="seconds")
    for d in new:
        d["decided_at"] = stamp
    Path(args.output).write_text("".join(json.dumps(d) + "\n" for d in new))
    if args.ledger and new:
        with Path(args.ledger).open("a") as fh:
            fh.write("".join(json.dumps(d) + "\n" for d in new))
    report = {
        "scorer_version": SCORER_VERSION,
        "records_scored": len(records),
        "skipped_secret_tier": skipped_secret,
        "skipped_empty": skipped_empty,
        "candidate_decisions": len(decisions),
        "new_decisions": len(new),
        "already_recorded": len(decisions) - len(new),
        **counts,
        "cost_usd": 0.0,
        "provider": "deterministic-local",
    }
    print(json.dumps(report, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
