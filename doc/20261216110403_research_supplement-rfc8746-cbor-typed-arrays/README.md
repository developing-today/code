# Research Supplement: RFC 8746 -- CBOR Tags for Typed Arrays

- **Batch**: `21513-b248` (`code-producer-seat`)
- **Track / Cells**: Track C (`C328`-`C330`)
- **Refs**: `#21513`, `#18437`, `#20785`

## Overview

RFC 8746 defines Concise Binary Object Representation (CBOR) tags for dense numeric Typed Arrays (Tags 64 through 87), Multi-dimensional Arrays (Tags 40 and 1040), and Homogeneous Arrays (Tag 41). Rather than encoding each numeric element as an individual CBOR data item, Typed Arrays pack raw binary values inside a CBOR byte string (`major type 2`) to eliminate per-element framing overhead and avoid unnecessary byte-swapping on little-endian hosts.

## Bit-Field Tag Layout (Tags 64-87)

The low 8 bits of tags `64..87` encode element type, signedness, endianness, and width directly in five bit fields (`0b010 | f | s | e | ll`):

- **`0b010`**: Constant prefix placing the range at 64-87.
- **`f`**: `0` for integer, `1` for IEEE 754 floating-point.
- **`s`**: For integers, `0` = unsigned, `1` = signed (two's complement).
- **`e`**: Endianness (`0` = big-endian / MSB first, `1` = little-endian / LSB first; Tag `68` is special-cased as clamped `uint8`, and Tag `76` is reserved).
- **`ll`**: Element size exponent; bytes per element equals `1 << (f + ll)` (covering 8/16/32/64-bit integers and binary16/32/64/128 IEEE 754 floats).

Selected IANA tag assignments:

- Unsigned ints: `64` (`uint8`), `65`-`67` (`uint16`/`32`/`64` BE), `68` (`uint8` clamped), `69`-`71` (`uint16`/`32`/`64` LE).
- Signed ints: `72` (`sint8`), `73`-`75` (`sint16`/`32`/`64` BE), `76` (reserved), `77`-`79` (`sint16`/`32`/`64` LE).
- Floats: `80`-`83` (`binary16`/`32`/`64`/`128` BE), `84`-`87` (`binary16`/`32`/`64`/`128` LE).

## Multi-Dimensional & Homogeneous Array Tags

- **Tag 40 (Row-Major) & Tag 1040 (Column-Major)**: Wraps a 2-element CBOR array `[dimensions, data]` where `data` is either a native CBOR array (major type 4) or a Typed Array (Tags 64-87). Assigning column-major to a 2-byte tag (`1040`) reflects row-major (`40`) as the compact default.
- **Tag 41 (Homogeneous Array)**: Indicates all elements in a classical CBOR array share a single type (redundant on Typed Arrays).

## Deterministic Encoding Note

RFC 8746 intentionally defines no single "preferred" endianness or numeric representation across Typed Arrays; protocols requiring deterministic CBOR encoding MUST specify which endianness and tag variants are permitted for each field.

## Primary Sources

- [RFC 8746 -- CBOR Tags for Typed Arrays](https://www.rfc-editor.org/info/rfc8746/)
- [IANA CBOR Tags Registry](https://www.iana.org/assignments/cbor-tags)
