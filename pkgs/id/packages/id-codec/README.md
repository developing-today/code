# ID codec helpers

`Rle.encode(bytes, max_bytes)` coalesces consecutive identical bytes into
`{ value, count }` records. `Rle.decode(runs, max_bytes)` restores the
original byte list. Both enforce the caller's uncompressed byte budget and
a 65,536-byte SDK ceiling; decoding checks run lengths before allocating
output, with no partial result on refusal. Counts must be positive.
Adjacent equal input runs decode normally; encoding produces one run for
each maximal sequence of equal bytes. Empty data is valid at budget zero.

This is an in-memory representation, not a wire format. RLE is useful for
repeated tile values; storing the run records can cost more for varied input.
There are no host calls or external dependencies.

## Unsigned varints

`Varint.encode(value)` encodes a `U64` as a minimal unsigned base-128 byte
sequence: `0` is `[0]`, `128` is `[128, 1]`, and `624485` is
`[229, 142, 38]`. The byte layout follows the unsigned groups described in
[WebAssembly's binary values reference](https://webassembly.github.io/spec/core/binary/values.html);
this API additionally requires a shortest encoding.

`Varint.decode_prefix(bytes)` returns the value and the number of bytes
consumed, leaving any suffix for the caller. Require the reported
`consumed` to equal the buffer length when decoding a standalone field.
The decoder checks at most ten bytes and distinguishes truncated, out-of-range,
and noncanonical encodings. It is unsigned only; this is not an existing app
or replay wire migration.

FrameDelta.between creates sparse byte replacements between equal-length
frames. FrameDelta.apply requires strictly increasing in-range offsets
and refuses no-op replacements. Both enforce the caller's byte budget
with an absolute 4,096-byte limit. This is a bounded in-memory structure,
not a wire format or a substitute for authenticating the base frame.

Varint.encode_signed and Varint.decode_signed_prefix use standard ZigZag
over the canonical unsigned format. Small magnitudes stay short, both
I64 endpoints round trip, and the decoder reports the same prefix length
and malformed-input errors as unsigned decoding. Existing formats do not
change unless a caller explicitly adopts the signed methods.
