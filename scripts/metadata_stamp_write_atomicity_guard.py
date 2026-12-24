#!/usr/bin/env python3
"""Metadata stamp write atomicity guard (#16096).

A stamped Metadata record persisted to a durable store must be
written atomically and read back exactly: a partial/torn write
accepted as whole, a readback digest mismatch, concurrent writers
without epoch ordering, a write acknowledged before it is durable,
or a rollback to an older epoch are findings. Pure core; the
durable-store canary stays with the umbrella.
"""
from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class Write:
    record_id: str
    epoch: int = 2
    previous_epoch: int = 1
    bytes_written: int = 100
    bytes_expected: int = 100
    torn_write_accepted: bool = False
    readback_digest_matches: bool = True
    concurrent_writers: int = 1
    epoch_ordered: bool = True
    acked_before_durable: bool = False


def validate(items) -> list:
    f = []
    for w in items:
        p = f"{w.record_id}:"
        if w.bytes_written < w.bytes_expected and w.torn_write_accepted:
            f.append(f"{p} partial stamp write accepted as whole "
                     f"({w.bytes_written}/{w.bytes_expected})")
        if w.bytes_written < w.bytes_expected and not w.torn_write_accepted:
            pass  # rejected partial write is the sound path
        if not w.readback_digest_matches:
            f.append(f"{p} stamp readback digest mismatch")
        if w.concurrent_writers > 1 and not w.epoch_ordered:
            f.append(f"{p} concurrent stamp writers without epoch ordering")
        if w.acked_before_durable:
            f.append(f"{p} stamp write acknowledged before durable")
        if w.epoch < w.previous_epoch:
            f.append(f"{p} stamp epoch rolled back "
                     f"({w.previous_epoch} -> {w.epoch})")
        if w.bytes_written < 0 or w.bytes_expected <= 0:
            f.append(f"{p} stamp byte counts invalid")
    return f


def _sound():
    return Write("rec-1")


def _self_check():
    assert validate([_sound()]) == []
    assert validate([Write("rec-1", 1, 2, 10, 100, True, False, 3,
                           False, True)])
    print("metadata_stamp_write_atomicity_guard self-check OK")


if __name__ == "__main__":
    _self_check()
