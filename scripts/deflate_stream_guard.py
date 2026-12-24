#!/usr/bin/env python3
"""Streaming DEFLATE decompressor guardrails (issue #25926).

Caps inflated output while decoding RFC 1951 DEFLATE streams so a
zip-bomb cannot exhaust memory in HTTP/archive ingestion: an absolute
max-inflated-bytes cap and an output-expansion ratio cap, enforced
incrementally (abort as soon as a cap is crossed, never after
materialising the whole output).  Overlapping LZ77 back-references
are accounted by counting actual emitted bytes, which is exactly
what the caps bound.
"""
from __future__ import annotations

import zlib

DEFAULT_MAX_INFLATED = 64 * 1024 * 1024
DEFAULT_MAX_RATIO = 100.0
# Ratio is only judged once enough input has been seen that a small
# legitimate stream's fixed overhead cannot trip it spuriously.
RATIO_MIN_INPUT = 1024


class InflateCapExceeded(Exception):
    def __init__(self, kind, produced, consumed):
        super().__init__(
            f"deflate {kind} cap exceeded: produced={produced} "
            f"consumed={consumed}")
        self.kind = kind
        self.produced = produced
        self.consumed = consumed


class InflateGuard:
    """Incremental byte accountant for a streaming inflater."""

    def __init__(self, max_inflated=DEFAULT_MAX_INFLATED,
                 max_ratio=DEFAULT_MAX_RATIO):
        if max_inflated <= 0:
            raise ValueError("max_inflated must be positive")
        if max_ratio <= 1:
            raise ValueError("max_ratio must exceed 1")
        self.max_inflated = max_inflated
        self.max_ratio = max_ratio
        self.consumed = 0
        self.produced = 0

    def account(self, input_bytes, output_bytes):
        if input_bytes < 0 or output_bytes < 0:
            raise ValueError("byte counts must be non-negative")
        self.consumed += input_bytes
        self.produced += output_bytes
        if self.produced > self.max_inflated:
            raise InflateCapExceeded("max-inflated", self.produced,
                                     self.consumed)
        if (self.consumed >= RATIO_MIN_INPUT
                and self.produced > self.max_ratio * self.consumed):
            raise InflateCapExceeded("expansion-ratio", self.produced,
                                     self.consumed)
        return self.produced


def decompress_capped(data, max_inflated=DEFAULT_MAX_INFLATED,
                      max_ratio=DEFAULT_MAX_RATIO, wbits=-zlib.MAX_WBITS,
                      chunk=65536):
    """Inflate `data` under the caps; raise InflateCapExceeded early.

    Uses decompressobj with a bounded max_length so output is produced
    (and accounted) in chunks rather than all at once.
    """
    guard = InflateGuard(max_inflated, max_ratio)
    inflater = zlib.decompressobj(wbits)
    out = bytearray()
    pending = bytes(data)
    while True:
        piece = inflater.decompress(pending, chunk)
        consumed_now = len(pending) - len(inflater.unconsumed_tail)
        guard.account(consumed_now, len(piece))
        out.extend(piece)
        pending = inflater.unconsumed_tail
        if inflater.eof:
            break
        if not piece and not pending:
            break
    tail = inflater.flush()
    guard.account(0, len(tail))
    out.extend(tail)
    return bytes(out)


def estimate_expansion(tokens):
    """Upper-bound emitted bytes for LZ77 tokens.

    tokens: iterable of ("literal", n) or ("match", length, distance).
    Overlapping matches (distance < length) still emit `length` bytes;
    the estimate counts them in full, matching the guard's accounting.
    """
    total = 0
    for token in tokens:
        kind = token[0]
        if kind == "literal":
            total += token[1]
        elif kind == "match":
            length, distance = token[1], token[2]
            if length <= 0 or distance <= 0:
                raise ValueError("match length/distance must be positive")
            if distance > 32768:  # RFC 1951 window
                raise ValueError("match distance exceeds 32K window")
            total += length
        else:
            raise ValueError(f"unknown token kind {kind!r}")
    return total


def _self_check():
    raw = b"hello deflate guard " * 100
    comp = zlib.compressobj(wbits=-zlib.MAX_WBITS)
    blob = comp.compress(raw) + comp.flush()
    assert decompress_capped(blob) == raw
    try:
        decompress_capped(blob, max_inflated=100)
    except InflateCapExceeded as exc:
        assert exc.kind == "max-inflated"
    else:
        raise AssertionError("cap not enforced")
    print("deflate_stream_guard self-check ok")


if __name__ == "__main__":
    _self_check()
