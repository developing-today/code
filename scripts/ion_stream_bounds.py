#!/usr/bin/env python3
"""Amazon Ion stream framing / symbol-table bounds — issue #25742.

Checks the invariants an Ion binary ingest/emit path must hold: every
stream (and every concatenated chunk) starts with the Ion Version
Marker and resets the local symbol table, symbol IDs never exceed
max_id, application symbols never use the reserved $-prefix, and
shared symbol table imports have sane name/version/max_id bounds.
"""

from __future__ import annotations

IVM = bytes((0xE0, 0x01, 0x00, 0xEA))  # Ion 1.0
SYSTEM_MAX_ID = 9  # $0 is null symbol; 1..9 are system symbols


class IonError(ValueError):
    pass


def decode_varuint(data: bytes, pos: int = 0) -> tuple[int, int]:
    """Ion VarUInt: 7 bits/byte, high bit set on the final byte."""
    value = 0
    start = pos
    while True:
        if pos >= len(data):
            raise IonError("truncated VarUInt")
        if pos - start >= 10:
            raise IonError("VarUInt too long (>64 bits)")
        byte = data[pos]
        pos += 1
        value = (value << 7) | (byte & 0x7F)
        if byte & 0x80:
            return value, pos


def check_stream_start(data: bytes) -> None:
    if len(data) < len(IVM) or data[: len(IVM)] != IVM:
        raise IonError("stream does not start with Ion Version Marker")


def validate_concatenation(chunks) -> int:
    """Each chunk is a fresh stream: IVM required, symbol table resets."""
    count = 0
    for chunk in chunks:
        check_stream_start(chunk)
        count += 1
    if count == 0:
        raise IonError("no streams")
    return count


def local_max_id(local_symbols, imports=()) -> int:
    total = SYSTEM_MAX_ID
    for imp in imports:
        total += imp["max_id"]
    return total + len(list(local_symbols))


def check_symbol_id(symbol_id: int, max_id: int) -> None:
    if not isinstance(symbol_id, int) or symbol_id < 0:
        raise IonError(f"invalid symbol id {symbol_id!r}")
    if symbol_id > max_id:
        raise IonError(f"symbol id {symbol_id} exceeds max_id {max_id}")


def validate_local_symbols(names) -> None:
    seen: set[str] = set()
    for name in names:
        if not isinstance(name, str) or not name:
            raise IonError("local symbol names must be non-empty strings")
        if name.startswith("$"):
            raise IonError(f"application symbol {name!r} uses reserved $-prefix")
        if name in seen:
            raise IonError(f"duplicate local symbol {name!r}")
        seen.add(name)


def validate_shared_imports(imports) -> int:
    """Return total imported max_id; imports must be strictly bounded."""
    total = 0
    seen: set[tuple[str, int]] = set()
    for imp in imports:
        name, version, max_id = imp.get("name"), imp.get("version"), imp.get("max_id")
        if not isinstance(name, str) or not name or name.startswith("$"):
            raise IonError(f"invalid shared symbol table name {name!r}")
        if not isinstance(version, int) or version < 1:
            raise IonError("shared symbol table version must be >= 1")
        if not isinstance(max_id, int) or max_id < 0:
            raise IonError("shared symbol table max_id must be >= 0")
        if (name, version) in seen:
            raise IonError(f"duplicate import {name} v{version}")
        seen.add((name, version))
        total += max_id
    return total


def _self_check() -> None:
    assert decode_varuint(bytes((0x81,))) == (1, 1)
    validate_concatenation([IVM + b"\x10", IVM])
    check_symbol_id(9, SYSTEM_MAX_ID)
    print("ion_stream_bounds self-check ok")


if __name__ == "__main__":
    _self_check()
