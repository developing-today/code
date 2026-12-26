#!/usr/bin/env python3
"""IDBUNDLE/2 streaming backup core (#22035 bounded slice).

Pure planning/validation: 64 KiB chunk plan with a digest chain over a
manifest, restore admission (generation + digest chain must verify before
any payload byte is written), stale lock/FD hygiene decisions, and a
compaction trigger. Host I/O wiring stays on the umbrella.
"""

from __future__ import annotations

import hashlib
import json
import sys

CHUNK = 65536
FORMAT = "IDBUNDLE/2"


def chunk_plan(size: int) -> list[tuple[int, int]]:
    if size < 0:
        raise ValueError("negative size")
    return [(off, min(CHUNK, size - off)) for off in range(0, size, CHUNK)] or [(0, 0)]


def digest_chain(chunks: list[bytes]) -> str:
    h = hashlib.sha256(FORMAT.encode())
    for c in chunks:
        if len(c) > CHUNK:
            raise ValueError("chunk exceeds 64 KiB streaming bound")
        h = hashlib.sha256(h.digest() + hashlib.sha256(c).digest())
    return h.hexdigest()


def _valid_payload_name(name: object) -> bool:
    return (
        isinstance(name, str)
        and bool(name)
        and name not in (".", "..")
        and not any(char in name for char in ("/", "\\", ":", "\0"))
    )


def build_manifest(name: str, chunks: list[bytes], generation: int) -> dict:
    if not _valid_payload_name(name):
        raise ValueError("unsafe payload name")
    if type(generation) is not int or generation < 1:
        raise ValueError("generation must be >= 1")
    return {
        "format": FORMAT,
        "name": name,
        "generation": generation,
        "size": sum(len(c) for c in chunks),
        "chunks": len(chunks),
        "chain": digest_chain(chunks),
    }


def admit_restore(manifest: dict, chunks: list[bytes], current_generation: int) -> dict:
    """Refuse (never partially write) unless format, size, chain, and
    generation monotonicity all verify."""
    reasons = []
    if manifest.get("format") != FORMAT:
        reasons.append("format")
    if not _valid_payload_name(manifest.get("name")):
        reasons.append("name")
    size = manifest.get("size")
    if type(size) is not int or size != sum(len(c) for c in chunks):
        reasons.append("size")
    count = manifest.get("chunks")
    if type(count) is not int or count != len(chunks):
        reasons.append("chunk-count")
    try:
        if manifest.get("chain") != digest_chain(chunks):
            reasons.append("digest-chain")
    except ValueError:
        reasons.append("chunk-bound")
    generation = manifest.get("generation")
    if type(current_generation) is not int or current_generation < 0:
        reasons.append("current-generation")
    elif (
        type(generation) is not int
        or generation < 1
        or generation <= current_generation
    ):
        reasons.append("generation-not-newer")
    return {"admit": not reasons, "refusals": reasons}


def stale_lock_decision(
    lock_age_s: float,
    pid_alive: bool,
    heartbeat_age_s: float,
    stale_after_s: float = 300.0,
) -> str:
    """A lock is reclaimable only when its owner is dead AND heartbeat is
    stale; a live owner is never preempted however old the lock file is."""
    if pid_alive:
        return "hold-live-owner"
    if heartbeat_age_s > stale_after_s and lock_age_s > stale_after_s:
        return "reclaim"
    return "wait-owner-maybe-restarting"


def compaction_due(
    live_bytes: int,
    dead_bytes: int,
    min_dead_ratio: float = 0.5,
    min_total: int = 1 << 20,
) -> bool:
    total = live_bytes + dead_bytes
    return total >= min_total and total > 0 and dead_bytes / total >= min_dead_ratio


def self_check() -> dict:
    chunks = [b"a" * CHUNK, b"tail"]
    m = build_manifest("world.redb", chunks, 3)
    assert admit_restore(m, chunks, 2)["admit"]
    assert not admit_restore(m, [b"a" * CHUNK, b"evil"], 2)["admit"]
    assert stale_lock_decision(9999, True, 9999) == "hold-live-owner"
    return {"ok": True, "format": FORMAT}


if __name__ == "__main__":
    print(json.dumps(self_check()))
    sys.exit(0)
