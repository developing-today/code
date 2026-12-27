#!/usr/bin/env python3
"""Foreign-store adapter contract + conformance harness (#22233, IDEA-0165).

One contract lets foreign stores stand behind ID's store ports,
admitted by a conformance harness whose interop matrix is the
record of which adapters pass. Pure harness core: an adapter is any
object with put(key, bytes), get(key)->bytes|None, delete(key),
list(prefix)->sorted keys. The harness runs the contract checks
against a fresh adapter instance and returns a matrix row; an
adapter is admitted only if every check passes — partial passes are
recorded, never admitted. Checks pin the semantics the ports rely
on: round-trip fidelity (incl. empty and binary values), overwrite,
delete-then-absent, missing-key None (not exception), prefix
listing sorted and bounded to the prefix, key isolation (no
prefix bleed or same-leaf value aliasing), and refusal of empty/non-string keys.
Real adapters (Postgres-over-HTTP, IndexedDB) remain on #22233.
"""

import sys

CHECKS = (
    "round_trip",
    "empty_value",
    "binary_value",
    "overwrite",
    "delete_absent",
    "missing_none",
    "prefix_list_sorted",
    "prefix_isolation",
    "bad_key_refused",
)


def _expect(cond, msg):
    if not cond:
        raise AssertionError(msg)


def run_conformance(make_adapter):
    """make_adapter() -> fresh empty adapter. Returns matrix row dict."""
    results = {}

    def check(name, fn):
        try:
            fn(make_adapter())
            results[name] = "pass"
        except Exception as exc:  # harness records, never propagates
            results[name] = "fail: %s" % exc

    check(
        "round_trip",
        lambda a: (a.put("k1", b"v1"), _expect(a.get("k1") == b"v1", "round trip")),
    )
    check(
        "empty_value",
        lambda a: (a.put("k", b""), _expect(a.get("k") == b"", "empty value")),
    )
    check(
        "binary_value",
        lambda a: (
            a.put("k", bytes(range(256))),
            _expect(a.get("k") == bytes(range(256)), "binary value"),
        ),
    )

    def overwrite(a):
        a.put("k", b"old")
        a.put("k", b"new")
        _expect(a.get("k") == b"new", "overwrite wins")

    check("overwrite", overwrite)

    def delete_absent(a):
        a.put("app/deleted", b"v")
        a.put("app/retained", b"neighbor")
        for _ in range(2):
            a.delete("app/deleted")
            _expect(a.get("app/deleted") is None, "deleted key absent")
            _expect(a.list("app/") == ["app/retained"], "delete updates prefix listing")
            _expect(
                a.get("app/retained") == b"neighbor",
                "delete preserves neighboring value",
            )

    check("delete_absent", delete_absent)
    check(
        "missing_none",
        lambda a: _expect(a.get("never-written") is None, "missing key is None"),
    )

    def prefix_list(a):
        for k in ("app/b", "app/a", "app/c"):
            a.put(k, b"v")
        _expect(a.list("app/") == ["app/a", "app/b", "app/c"], "prefix list sorted")

    check("prefix_list_sorted", prefix_list)

    def isolation(a):
        a.put("app/x", b"1")
        a.put("apple/x", b"2")
        a.put("other", b"3")
        _expect(a.list("app/") == ["app/x"], "no prefix bleed")
        _expect(a.get("app/x") == b"1", "prefix neighbors retain distinct values")
        _expect(a.get("apple/x") == b"2", "prefix neighbors retain distinct values")
        _expect(a.get("other") == b"3", "prefix writes preserve unrelated values")

    check("prefix_isolation", isolation)

    def bad_key(a):
        for bad in ("", None, 42):
            try:
                a.put(bad, b"v")
            except Exception:
                continue
            raise AssertionError("bad key %r accepted" % (bad,))

    check("bad_key_refused", bad_key)

    admitted = all(results.get(c) == "pass" for c in CHECKS)
    return {"checks": results, "admitted": admitted}


class MemoryStore:
    """Reference adapter: the contract's floor implementation."""

    def __init__(self):
        self._data = {}

    @staticmethod
    def _key(key):
        if not isinstance(key, str) or not key:
            raise ValueError("key must be a non-empty string")
        return key

    def put(self, key, value):
        if not isinstance(value, (bytes, bytearray)):
            raise ValueError("value must be bytes")
        self._data[self._key(key)] = bytes(value)

    def get(self, key):
        return self._data.get(self._key(key))

    def delete(self, key):
        self._data.pop(self._key(key), None)

    def list(self, prefix):
        if not isinstance(prefix, str):
            raise ValueError("prefix must be a string")
        return sorted(k for k in self._data if k.startswith(prefix))


def self_check():
    row = run_conformance(MemoryStore)
    assert row["admitted"], row
    print("foreign_store_conformance self-check ok")


if __name__ == "__main__":
    self_check()
    sys.exit(0)
