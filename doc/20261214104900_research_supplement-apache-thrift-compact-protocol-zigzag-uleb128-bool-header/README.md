# Research Supplement: Apache Thrift Compact Protocol (`TCompactProtocol`) Wire Format

- **Batch**: `21513-b154` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C202`-`C204`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the Apache Thrift [Compact Protocol Specification](https://github.com/apache/thrift/blob/master/doc/specs/thrift-compact-protocol.md) and [Thrift RPC Specification](https://github.com/apache/thrift/blob/master/doc/specs/thrift-rpc.md), covering ZigZag + ULEB128 integer encoding, context-dependent boolean encoding, floating-point/UUID endianness, and RPC message framing.

## 2. ZigZag vs Non-ZigZag ULEB128 Varints (`C202`)

`TCompactProtocol` compresses integer fields by combining ZigZag encoding with ULEB128 varints (7 payload bits per byte, LSB first, MSB continuation bit):

- **Signed integers (`i16`, `i32`, `i64`)**: First transformed via ZigZag (`(n << 1) ^ (n >> 63)` for 64-bit; inverse `(n >>> 1) ^ -(n & 1)`) so small-magnitude negative integers encode into 1 byte (`0 -> 0`, `-1 -> 1`, `1 -> 2`, `-2 -> 3`), then written as ULEB128 varint.
- **Single-byte integers (`i8`, `byte`)**: Written directly as 1 byte without ZigZag or varint framing.
- **Unsigned/non-ZigZag varints**: `binary`/`string` byte lengths and the RPC message `seq id` (signed 32-bit) are encoded as raw ULEB128 varints **without** ZigZag transformation. Applying ZigZag to lengths or `seq id` is a classic wire-compatibility bug.

## 3. Context-Dependent Booleans, Strings, Doubles & UUIDs (`C203`)

- **Booleans**: Encoded differently depending on context:
  - Inside a `struct`, a `bool` field's truth value is folded directly into the field header type nibble (0 extra payload bytes).
  - Inside a `list`, `set`, or `map`, `bool` elements are encoded as a 1-byte `i8` with `true = 1` and `false = 2` (not `0`).
- **Strings**: Written as `binary` (varint byte length + UTF-8 bytes) with no trailing NUL terminator.
- **Doubles**: Written as 8-byte IEEE 754 floating-point values in **little-endian** byte order.
- **UUIDs**: Written as raw 128-bit values in standard **big-endian** byte order without transformation.

## 4. RPC Message Header and Framing (`C204`)

A Compact Protocol RPC message begins with a 2-byte fixed header followed by varint `seq id` and string `name`:

- Byte 0: Protocol ID `0x82` (`1000 0010`).
- Byte 1: Upper 3 bits = message type (`Call = 1`, `Reply = 2`, `Exception = 3`, `Oneway = 4`); lower 5 bits = version `00001` (`1`).
- **Multiplexing & `Oneway` caveats**: Multiplexed services prefix `name` with `<service>:<method>` (incompatible with non-multiplexed peers); `Oneway` calls (`void` return, no declared exceptions) skip the reply phase entirely.

## 5. Actionable Engineering & Lint Takeaways

1. **Separate signed ZigZag varint helpers from raw ULEB128 length/`seq_id` helpers**: Prevent subtle interoperability failures on large payloads or negative/wrapped sequence IDs.
2. **Test `bool` serialization both as struct fields and as container elements (`true=1`, `false=2`)**: Catch encoders that accidentally emit `0` for `false` in lists or maps.
3. **Validate protocol byte `0x82`, version `1`, and maximum varint byte length on untrusted inputs**: Guard decoders against malformed frames and unbounded varint loops.

## 6. References

- [Apache Thrift: Compact Protocol Specification](https://github.com/apache/thrift/blob/master/doc/specs/thrift-compact-protocol.md)
- [Apache Thrift: Remote Procedure Call Specification](https://github.com/apache/thrift/blob/master/doc/specs/thrift-rpc.md)
