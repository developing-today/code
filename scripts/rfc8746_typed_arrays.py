"""RFC 8746 CBOR typed-array codec and vectors (issue #26582).

Tag map (RFC 8746 section 2): 64 uint8, 65/66/67 uint16/32/64 BE,
68 uint8 clamped, 69/70/71 uint16/32/64 LE, 72 sint8, 73/74/75
sint16/32/64 BE, 77/78/79 sint16/32/64 LE, 80/81/82/83
float16/32/64/128 BE, 84/85/86/87 float16/32/64/128 LE.
Tag 40 is a row-major multi-dimensional array, tag 1040 the
column-major form; both wrap [dimensions, typed-array].

Deterministic endianness selection (the interpretation recorded for
this repo): encoders default to little-endian for multi-byte element
types (tags 69-71, 77-79, 84-86) because every host this repo targets
is little-endian; big-endian tags are emitted only when the caller
explicitly requests byte_order="big" for interop. 8-bit types have no
byte order. Decoders accept both. Float128 (83/87) is recognised in
the tag map but not coded here — Python has no IEEE quad type — and
raises UnsupportedTypedArray rather than silently narrowing.

Refs #21513, #18437, #20785 (batch 21513-b248 Track C).
Library module; no command line (operator-script contract #3352).
"""

from __future__ import annotations

import struct

# tag -> (struct format char, element size, byte order or None)
_TAG_INFO: dict[int, tuple[str, int, str | None]] = {
    64: ("B", 1, None),
    65: ("H", 2, "big"),
    66: ("I", 4, "big"),
    67: ("Q", 8, "big"),
    68: ("B", 1, None),
    69: ("H", 2, "little"),
    70: ("I", 4, "little"),
    71: ("Q", 8, "little"),
    72: ("b", 1, None),
    73: ("h", 2, "big"),
    74: ("i", 4, "big"),
    75: ("q", 8, "big"),
    77: ("h", 2, "little"),
    78: ("i", 4, "little"),
    79: ("q", 8, "little"),
    80: ("e", 2, "big"),
    81: ("f", 4, "big"),
    82: ("d", 8, "big"),
    84: ("e", 2, "little"),
    85: ("f", 4, "little"),
    86: ("d", 8, "little"),
}
CLAMPED_TAG = 68
_KIND_TAGS: dict[tuple[str, str | None], int] = {
    ("uint8", None): 64,
    ("uint16", "big"): 65,
    ("uint32", "big"): 66,
    ("uint64", "big"): 67,
    ("uint8clamped", None): 68,
    ("uint16", "little"): 69,
    ("uint32", "little"): 70,
    ("uint64", "little"): 71,
    ("sint8", None): 72,
    ("sint16", "big"): 73,
    ("sint32", "big"): 74,
    ("sint64", "big"): 75,
    ("sint16", "little"): 77,
    ("sint32", "little"): 78,
    ("sint64", "little"): 79,
    ("float16", "big"): 80,
    ("float32", "big"): 81,
    ("float64", "big"): 82,
    ("float16", "little"): 84,
    ("float32", "little"): 85,
    ("float64", "little"): 86,
}
MULTI_ROW_MAJOR = 40
MULTI_COLUMN_MAJOR = 1040


class UnsupportedTypedArray(ValueError):
    """Raised for recognised-but-uncoded tags (float128, reserved 76)."""


def _head(major: int, value: int) -> bytes:
    if value < 24:
        return bytes([(major << 5) | value])
    if value < 256:
        return bytes([(major << 5) | 24, value])
    if value < 65536:
        return bytes([(major << 5) | 25]) + value.to_bytes(2, "big")
    if value < 2**32:
        return bytes([(major << 5) | 26]) + value.to_bytes(4, "big")
    return bytes([(major << 5) | 27]) + value.to_bytes(8, "big")


def _read_head(data: bytes, offset: int) -> tuple[int, int, int]:
    if offset >= len(data):
        raise ValueError("truncated CBOR")
    first = data[offset]
    major, info = first >> 5, first & 0x1F
    if info < 24:
        return major, info, offset + 1
    widths = {24: 1, 25: 2, 26: 4, 27: 8}
    if info not in widths:
        raise ValueError(f"indefinite/reserved additional info {info}")
    width = widths[info]
    end = offset + 1 + width
    if end > len(data):
        raise ValueError("truncated CBOR head")
    return major, int.from_bytes(data[offset + 1 : end], "big"), end


def select_tag(kind: str, byte_order: str = "little") -> int:
    """Deterministic tag selection: little-endian unless told otherwise."""
    if kind in ("uint8", "uint8clamped", "sint8"):
        return _KIND_TAGS[(kind, None)]
    if byte_order not in ("little", "big"):
        raise ValueError(f"byte_order must be little|big: {byte_order!r}")
    try:
        return _KIND_TAGS[(kind, byte_order)]
    except KeyError:
        raise UnsupportedTypedArray(f"unknown typed-array kind {kind!r}") from None


def encode(values: list, kind: str, byte_order: str = "little") -> bytes:
    """Encode a dense typed array as tag + byte string."""
    tag = select_tag(kind, byte_order)
    fmt, size, order = _TAG_INFO[tag]
    if tag == CLAMPED_TAG:
        values = [max(0, min(255, int(v))) for v in values]
    prefix = "<" if order == "little" else ">"
    payload = b"".join(struct.pack(prefix + fmt, v) for v in values)
    assert len(payload) == size * len(values)
    return _head(6, tag) + _head(2, len(payload)) + payload


def decode(data: bytes) -> tuple[int, list]:
    """Decode a dense typed array; returns (tag, values)."""
    tag, values, offset = _decode_at(data, 0)
    if offset != len(data):
        raise ValueError("trailing bytes after typed array")
    return tag, values


def _decode_at(data: bytes, offset: int) -> tuple[int, list, int]:
    major, tag, offset = _read_head(data, offset)
    if major != 6:
        raise ValueError("typed array must start with a CBOR tag")
    if tag in (76, 83, 87):
        raise UnsupportedTypedArray(f"tag {tag} recognised but not coded")
    if tag not in _TAG_INFO:
        raise ValueError(f"not a typed-array tag: {tag}")
    fmt, size, order = _TAG_INFO[tag]
    major, length, offset = _read_head(data, offset)
    if major != 2:
        raise ValueError("typed array content must be a byte string")
    end = offset + length
    if end > len(data):
        raise ValueError("truncated typed-array payload")
    if length % size:
        raise ValueError(f"payload {length} not a multiple of element size {size}")
    prefix = "<" if order == "little" else ">"
    values = [
        struct.unpack(prefix + fmt, data[i : i + size])[0]
        for i in range(offset, end, size)
    ]
    return tag, values, end


def encode_multi(
    dimensions: list[int],
    values: list,
    kind: str,
    byte_order: str = "little",
    column_major: bool = False,
) -> bytes:
    """Encode tag 40 (row-major) / 1040 (column-major) multi-dim array.

    `values` are given in row-major logical order; for column-major
    they are transposed into column-major storage order on the wire.
    """
    count = 1
    for dim in dimensions:
        if dim < 0:
            raise ValueError(f"negative dimension {dim}")
        count *= dim
    if count != len(values):
        raise ValueError(f"dimensions {dimensions} hold {count}, got {len(values)}")
    stored = _to_column_major(values, dimensions) if column_major else list(values)
    tag = MULTI_COLUMN_MAJOR if column_major else MULTI_ROW_MAJOR
    dims = _head(4, len(dimensions)) + b"".join(_head(0, d) for d in dimensions)
    return _head(6, tag) + _head(4, 2) + dims + encode(stored, kind, byte_order)


def decode_multi(data: bytes) -> tuple[list[int], int, list]:
    """Decode tag 40/1040; returns (dimensions, inner tag, row-major values)."""
    major, tag, offset = _read_head(data, 0)
    if major != 6 or tag not in (MULTI_ROW_MAJOR, MULTI_COLUMN_MAJOR):
        raise ValueError("not a multi-dimensional typed array (tag 40/1040)")
    major, arity, offset = _read_head(data, offset)
    if major != 4 or arity != 2:
        raise ValueError("multi-dim content must be [dimensions, typed-array]")
    major, ndims, offset = _read_head(data, offset)
    if major != 4:
        raise ValueError("dimensions must be an array")
    dimensions = []
    for _ in range(ndims):
        major, dim, offset = _read_head(data, offset)
        if major != 0:
            raise ValueError("dimensions must be unsigned integers")
        dimensions.append(dim)
    inner_tag, stored, offset = _decode_at(data, offset)
    if offset != len(data):
        raise ValueError("trailing bytes after multi-dim array")
    count = 1
    for dim in dimensions:
        count *= dim
    if count != len(stored):
        raise ValueError(f"dimensions {dimensions} hold {count}, got {len(stored)}")
    values = _transpose(stored, dimensions) if tag == MULTI_COLUMN_MAJOR else stored
    return dimensions, inner_tag, values


def _strides(dimensions: list[int], column_major: bool) -> list[int]:
    strides, acc = [], 1
    order = dimensions if column_major else list(reversed(dimensions))
    for dim in order:
        strides.append(acc)
        acc *= dim
    return strides if column_major else list(reversed(strides))


def _reorder(values: list, dimensions: list[int], from_column_major: bool) -> list:
    """Re-store `values` in the opposite major order."""
    if len(dimensions) < 2:
        return list(values)
    src = _strides(dimensions, from_column_major)
    dst = _strides(dimensions, not from_column_major)
    out: list = [None] * len(values)
    for flat, value in enumerate(values):
        coords = [(flat // s) % d if d else 0 for s, d in zip(src, dimensions)]
        out[sum(c * s for c, s in zip(coords, dst))] = value
    return out


def _transpose(values: list, dimensions: list[int]) -> list:
    """Column-major storage order -> row-major logical order."""
    return _reorder(values, dimensions, from_column_major=True)


def _to_column_major(values: list, dimensions: list[int]) -> list:
    """Row-major logical order -> column-major storage order."""
    return _reorder(values, dimensions, from_column_major=False)
