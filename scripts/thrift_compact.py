#!/usr/bin/env python3
"""Apache Thrift Compact Protocol wire vectors — issue #25652.

Pins the encodings that are easy to conflate:
- message header starts with protocol id 0x82, then version/type byte;
- lengths and seq_id are raw unsigned varints (ULEB128), NOT ZigZag;
- i16/i32/i64 values are ZigZag then ULEB128;
- bool in a container is a byte (true=1, false=2), while a bool struct
  field carries its value in the field-header type nibble (1/2) with
  no separate value byte.
"""

from __future__ import annotations

PROTOCOL_ID = 0x82
VERSION_2 = 0x02
TYPE_CALL, TYPE_REPLY, TYPE_EXCEPTION, TYPE_ONEWAY = 1, 2, 3, 4

# Compact field/container element types.
CT_STOP = 0x00
CT_BOOLEAN_TRUE = 0x01
CT_BOOLEAN_FALSE = 0x02
CT_BYTE = 0x03
CT_I16 = 0x04
CT_I32 = 0x05
CT_I64 = 0x06
CT_DOUBLE = 0x07
CT_BINARY = 0x08
CT_LIST = 0x09
CT_SET = 0x0A
CT_MAP = 0x0B
CT_STRUCT = 0x0C


def write_uvarint(value: int) -> bytes:
    if value < 0:
        raise ValueError("uvarint cannot be negative")
    out = bytearray()
    while True:
        byte = value & 0x7F
        value >>= 7
        if value:
            out.append(byte | 0x80)
        else:
            out.append(byte)
            return bytes(out)


def read_uvarint(data: bytes, pos: int = 0) -> tuple[int, int]:
    result = shift = 0
    while True:
        if pos >= len(data):
            raise ValueError("truncated varint")
        byte = data[pos]
        pos += 1
        result |= (byte & 0x7F) << shift
        if not byte & 0x80:
            return result, pos
        shift += 7
        if shift > 70:
            raise ValueError("varint too long")


def zigzag_encode(value: int) -> int:
    return (value << 1) ^ (value >> 63)


def zigzag_decode(value: int) -> int:
    return (value >> 1) ^ -(value & 1)


def write_i64(value: int) -> bytes:
    """i16/i32/i64: ZigZag first, then raw ULEB128."""
    return write_uvarint(zigzag_encode(value))


def read_i64(data: bytes, pos: int = 0) -> tuple[int, int]:
    raw, pos = read_uvarint(data, pos)
    return zigzag_decode(raw), pos


def write_binary(payload: bytes) -> bytes:
    """Length prefix is a raw ULEB128 — no ZigZag on lengths."""
    return write_uvarint(len(payload)) + payload


def message_header(msg_type: int, seq_id: int, name: str) -> bytes:
    if msg_type not in (TYPE_CALL, TYPE_REPLY, TYPE_EXCEPTION, TYPE_ONEWAY):
        raise ValueError(f"bad message type {msg_type}")
    if seq_id < 0:
        raise ValueError("seq_id is a raw uvarint, never negative/ZigZag")
    return (
        bytes([PROTOCOL_ID, VERSION_2 | (msg_type << 5)])
        + write_uvarint(seq_id)
        + write_binary(name.encode())
    )


def container_bool(value: bool) -> bytes:
    """Bool element inside list/set/map: one byte, true=1, false=2."""
    return bytes([CT_BOOLEAN_TRUE if value else CT_BOOLEAN_FALSE])


def read_container_bool(data: bytes, pos: int = 0) -> tuple[bool, int]:
    byte = data[pos]
    if byte == CT_BOOLEAN_TRUE:
        return True, pos + 1
    if byte == CT_BOOLEAN_FALSE:
        return False, pos + 1
    raise ValueError(f"invalid container bool byte {byte:#x}")


def struct_bool_field(field_id: int, previous_id: int, value: bool) -> bytes:
    """Bool struct field: value lives in the header type nibble."""
    ctype = CT_BOOLEAN_TRUE if value else CT_BOOLEAN_FALSE
    delta = field_id - previous_id
    if 0 < delta <= 15:
        return bytes([(delta << 4) | ctype])
    return bytes([ctype]) + field_id.to_bytes(2, "big", signed=True)


def main() -> int:
    assert message_header(TYPE_CALL, 0, "ping")[:2] == b"\x82\x22"
    assert write_i64(-1) == b"\x01" and write_i64(1) == b"\x02"
    # Length 300 is raw ULEB128 ac 02; ZigZag would give d8 04.
    assert write_binary(b"x" * 300)[:2] == b"\xac\x02"
    assert container_bool(False) == b"\x02"
    assert struct_bool_field(1, 0, True) == b"\x11"
    assert struct_bool_field(1, 0, False) == b"\x12"
    print("thrift_compact ok: 0x82 header, raw lengths, ZigZag ints, bool 1/2")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
