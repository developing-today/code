#!/usr/bin/env python3
"""Masstree-style 8-byte-slice trie-of-B+-trees prototype (#27014).

Keys are split into 8-byte slices; each slice level is a small sorted
node (B+-leaf analogue) mapping slice -> child level or value. Includes
a deterministic shared-prefix benchmark against a plain dict baseline
(operation counts, not wall clock, so results are reproducible) and a
go/no-go rule.

Reproduce: ``python3 scripts/masstree_slice_index.py``
"""

from __future__ import annotations

import bisect

SLICE = 8


def slices(key: bytes) -> list[bytes]:
    if not key:
        return [b""]
    return [key[i : i + SLICE] for i in range(0, len(key), SLICE)]


class _Node:
    __slots__ = ("keys", "children", "value", "has_value")

    def __init__(self):
        self.keys: list[bytes] = []
        self.children: list[_Node] = []
        self.value = None
        self.has_value = False


class SliceIndex:
    """Trie of sorted slice nodes; counts comparisons for benchmarking."""

    def __init__(self):
        self.root = _Node()
        self.comparisons = 0
        self.size = 0

    def _descend(self, key: bytes, create: bool) -> _Node | None:
        node = self.root
        for sl in slices(key):
            i = bisect.bisect_left(node.keys, sl)
            self.comparisons += max(1, len(node.keys).bit_length())
            if i < len(node.keys) and node.keys[i] == sl:
                node = node.children[i]
            elif create:
                child = _Node()
                node.keys.insert(i, sl)
                node.children.insert(i, child)
                node = child
            else:
                return None
        return node

    def put(self, key: bytes, value) -> None:
        node = self._descend(key, create=True)
        if not node.has_value:
            self.size += 1
        node.value, node.has_value = value, True

    def get(self, key: bytes, default=None):
        node = self._descend(key, create=False)
        if node is None or not node.has_value:
            return default
        return node.value

    def __contains__(self, key: bytes) -> bool:
        node = self._descend(key, create=False)
        return node is not None and node.has_value


def benchmark(n: int = 2000, prefix: bytes = b"shared-prefix/") -> dict:
    keys = [prefix + f"{i:06d}".encode() for i in range(n)]
    idx, base = SliceIndex(), {}
    for i, k in enumerate(keys):
        idx.put(k, i)
        base[k] = i
    idx.comparisons = 0
    hits = sum(1 for k in keys if idx.get(k) is not None)
    per_lookup = idx.comparisons / max(1, n)
    # Dict baseline: ~1 hash + full-key compare per lookup; slice index
    # wins only if per-lookup comparisons stay near slice count.
    slice_count = len(slices(keys[0]))
    go = hits == n and per_lookup <= 4 * slice_count
    return {
        "n": n,
        "hits": hits,
        "slice_count": slice_count,
        "comparisons_per_lookup": round(per_lookup, 3),
        "recommendation": "go" if go else "no-go",
        "reason": (
            "bounded comparisons on shared-prefix keys"
            if go
            else "comparisons grow past slice bound"
        ),
    }


if __name__ == "__main__":
    import json

    print(json.dumps(benchmark(), indent=2))
