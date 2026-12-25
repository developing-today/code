#!/usr/bin/env python3
"""Flat-file high-frequency capture bridge guard (#21503, IDEA-0559).

Workloads above ~1k-10k events/sec or sub-ms tick budgets append to a
local flat-file ring / MAC-authenticated stream; segments are periodically
sealed into compressed BlobObjects committed by a single signed
graph-journal segment entry. Loss is never silent.
"""

from __future__ import annotations

MIN_RATE = 1000
MAX_TICK_MS = 1.0


def bridge_warranted(events_per_sec, tick_budget_ms):
    return events_per_sec >= MIN_RATE or tick_budget_ms < MAX_TICK_MS


def validate_config(cfg):
    findings = []
    if cfg.get("ring_capacity_bytes", 0) <= 0:
        findings.append("ring capacity must be bounded and positive")
    if not cfg.get("mac_authenticated"):
        findings.append("capture stream must be MAC-authenticated")
    if cfg.get("seal_interval_ms", 0) <= 0:
        findings.append("segments must seal on a bounded interval")
    if not cfg.get("compression"):
        findings.append("sealed segments must be compressed BlobObjects")
    if cfg.get("entries_per_segment", 1) != 1:
        findings.append("each segment commits by a single signed journal entry")
    if not cfg.get("signed_entries"):
        findings.append("segment journal entries must be signed")
    if cfg.get("drop_policy") not in ("block", "drop_oldest_named"):
        findings.append("overflow drop policy must be named; silent loss refused")
    return findings


def seal_decision(segment, now_ms):
    """segment: seq/opened_ms/bytes/first_event/last_event/mac_ok."""
    findings = []
    if not segment.get("mac_ok"):
        findings.append("segment MAC verification failed: refuse to seal")
    if segment.get("last_event", 0) < segment.get("first_event", 0):
        findings.append("segment event range is inverted")
    due = now_ms - segment.get("opened_ms", now_ms) >= segment.get(
        "seal_interval_ms", 0
    )
    if findings:
        return "refuse", findings
    return ("seal" if due or segment.get("full") else "open"), []


def audit_sequence(segments):
    """Sealed segment seqs must be contiguous; gaps are named loss."""
    findings = []
    seqs = [s["seq"] for s in segments]
    if seqs != sorted(seqs):
        findings.append("segment sequence is not monotonic")
    for prev, cur in zip(seqs, seqs[1:]):
        if cur != prev + 1:
            findings.append(f"segment gap {prev} -> {cur}: capture loss must be named")
    for s in segments:
        if not s.get("blob_ref"):
            findings.append(f"segment {s['seq']} sealed without a BlobObject reference")
    return findings


def _self_check():
    assert bridge_warranted(5000, 16)
    assert bridge_warranted(10, 0.5)
    assert not bridge_warranted(10, 16)
    good = {
        "ring_capacity_bytes": 1 << 20,
        "mac_authenticated": True,
        "seal_interval_ms": 250,
        "compression": "zstd",
        "entries_per_segment": 1,
        "signed_entries": True,
        "drop_policy": "block",
    }
    assert validate_config(good) == []
    assert audit_sequence([{"seq": 1, "blob_ref": "b1"}, {"seq": 3, "blob_ref": "b3"}])
    print("flatfile_capture_bridge_guard self-check ok")


if __name__ == "__main__":
    _self_check()
