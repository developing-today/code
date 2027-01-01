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
consumed, leaving any suffix for the caller. Use
`Varint.decode_exact(bytes)` (or `decode_signed_exact` for ZigZag)
for one standalone field. The exact variants reject trailing bytes
and wrap malformed-prefix errors without changing the prefix APIs.
The unsigned prefix decoder checks at most ten bytes and distinguishes
truncated, out-of-range, and noncanonical encodings. For sequential fields,
advance by the returned byte count only after a successful decode. For an
isolated field, use an exact decoder so an unexpected suffix is not silently
accepted. Signed fields must use the matching ZigZag decoder: the bytes do
not identify which interpretation the writer chose. No existing replay
format or application changes by using these helpers in a new reader.

FrameDelta.between creates sparse byte replacements between equal-length
frames. FrameDelta.apply requires strictly increasing in-range offsets
and refuses no-op replacements. Both enforce the caller's byte budget
with an absolute 4,096-byte limit. The edit list alone does not identify or authenticate the base frame.

Varint.encode_signed and Varint.decode_signed_prefix use standard ZigZag
over the canonical unsigned format. Small magnitudes stay short, both
I64 endpoints round trip, and the decoder reports the same prefix length
and malformed-input errors as unsigned decoding. Existing formats do not
change unless a caller explicitly adopts the signed methods.

FrameDelta.encode and decode provide an explicit optional v1 envelope:
version byte 1, little-endian unsigned 16-bit frame length and edit count,
then three bytes per edit (little-endian index, replacement byte).
Decode rejects truncated, trailing, over-budget, out-of-range or unordered
records. Use apply_envelope or decode_and_apply to enforce the declared base length
and reject no-op replacements. The caller still supplies the actual base;
a matching length does not identify or authenticate it. No application adopts this format implicitly.

`FrameDelta.compose(old, first, second, max_bytes)` replaces two successive
in-memory deltas with one against the original base. The second delta is
validated against the intermediate frame, not against `old`. The result
omits bytes restored to their original value and uses the same sorted,
bounded representation. The caller still chooses the actual base and
wire encoding; composition does not change either format or identity.

Use `FrameDelta.reverse_edits(old, edits, max_bytes)` to prepare a game
editor's undo entry before discarding the original frame. It validates
the forward edits against `old` and returns replacements for just the
affected bytes, without constructing the new full frame. Apply those
reverse edits to the immediate result of the forward edit, not to
`old` or to a later frame of the same length. Keep the editor's revision
with the undo entry; the codec neither matches revisions nor manages
history. The existing delta representation is unchanged.

`Rle.normalize(runs, max_bytes)` validates the same expanded length
as `decode`, then merges adjacent equal runs without expanding
them. Nonadjacent runs remain in order. The result is the same
canonical sequence produced by encoding the decoded bytes.

`Rle.decode_window(runs, offset, length, max_bytes)` returns exactly the
half-open decoded byte window without expanding the surrounding bytes.
The complete stream must still be valid and fit the expanded-byte
budget; corruption after the requested window is not ignored. Empty
windows at the end are allowed. An out-of-bounds window is not clipped.

Use `Rle.slice_runs(runs, offset, length, max_bytes)` if the consumer
can keep the window compressed. It returns canonical runs for the
same half-open range. For example, counts of 3 and 2 for the same
byte form one run of length 3 when slicing offset 2 for three bytes.
The source's full expanded length still has to fit `max_bytes`;
a short window does not exempt the rest of the stream from validation.
This returns run records, not a new wire format.

Use `Rle.byte_at(runs, offset, max_bytes)` for an occasional single-cell
inspection. It returns one byte, not a one-element list, and rejects
the end offset rather than returning an empty value. It validates the
whole stream on each call. For a contiguous viewport row or repeated
reads, decode or slice one window instead of revalidating for each cell.

`FrameDelta.measure_between(old, next, max_bytes)` reports raw bytes,
the exact v1 sparse envelope size, and changed-byte count without
allocating a delta. Its recommendation prefers raw on ties; raw
does not require a base. The sizes exclude any additional framing,
and do not create or change a wire format.

### Checkpoint and sparse updates

Store a periodic full checkpoint whenever a reader must be able to start
without earlier frames. For repeated tile bytes, RLE can represent that
checkpoint in memory; its run records are not a wire format. Compare a
subsequent raw frame with its sparse envelope using
`FrameDelta.measure_between`. If choosing sparse, preserve the checkpoint
or predecessor identity separately and keep enough history to reconstruct it.

To restore, decode the checkpoint under its budget, then apply each sparse
envelope in order with `decode_and_apply`. It checks declared base length,
but cannot tell apart two different bases of equal length. See the tested
[`tests/CheckpointConsumer.roc`](tests/CheckpointConsumer.roc) for a checkpoint followed by one update
and a refused wrong-length base. No application uses this arrangement by default.

`FrameDelta.apply_window(old, edits, offset, length, max_bytes)` rebuilds
only a half-open output slice. All edits, including outside the slice, must
be canonical replacements against the supplied base. The full base and
edit list must fit the existing budget. A window at the end may be empty.
This helper does not change the envelope or identify the base frame.

`FrameDelta.decode_and_apply_window(old, encoded_delta, offset, length, max_bytes)`
reads the existing v1 envelope and reconstructs a slice only. It checks
the declared base length and validates even edits outside the slice.
An equal length does not identify the correct base.

`Rle.summarize(runs, max_bytes)` reports expanded bytes, input runs, and
the number of canonical runs after adjacent equal values are coalesced.
It validates the complete stream but does not allocate decoded bytes or
a normalized run list. The counts do not imply a serialized wire size.

## Exported functions and nominal types

- [`Rle`](Rle.roc) (exported via [`package.roc`](package.roc))
  - Types: `Run := { value : U8, count : U64 }`, `Failure := [OverByteBudget, EmptyRun]`, `Summary := { expanded_bytes : U64, input_runs : U64, canonical_runs : U64 }`, `WindowFailure := [Malformed(Failure), Outside]`.
  - Functions: `encode`, `decoded_len` (validates run lengths and returns expanded byte count without allocating), `summarize`, `normalize`, `concat` (concatenates two RLE streams into a canonical run list without expanding bytes), `is_canonical` (validates and checks for no adjacent equal byte values without expanding), `count_value` (counts occurrences of a target byte in `O(runs)`), `all_equal` (true when every byte equals `target` in `O(runs)`), `repeat_byte` (`O(1)` canonical stream of `count` copies of `value` without expanding), `contains_value` (`O(runs)` byte membership check), `first_index_of` (first expanded byte index without allocating), `last_index_of` (last expanded byte index without allocating), `reverse` (validates and reverses an RLE stream into canonical form without expanding bytes), `map_values` (maps byte values and re-normalizes adjacent equal runs), `replace_value` (replaces every occurrence of `from` with `to` and re-normalizes adjacent runs without expanding), `max_run_len` (longest canonical run length, or `0` for empty), `distinct_count` (counts distinct byte values without expanding bytes), `decode`, `decode_window`, `slice_runs`, `byte_at`, `budget`.
- [`Varint`](Varint.roc)
  - Types: `Decoded := { value : U64, consumed : U64 }`, `SignedDecoded := { value : I64, consumed : U64 }`, `Failure := [Truncated, Overflow, NonCanonical]`, `ExactFailure := [Prefix(Failure), TrailingBytes]`.
  - Functions: `max_bytes` (`10`), `encoded_len`, `encoded_signed_len`, `encoded_list_len`, `encoded_signed_list_len`, `encode`, `decode_prefix`, `decode_prefix_at` (zero-copy unsigned prefix decode at a byte `offset`), `encode_signed`, `decode_signed_prefix`, `decode_signed_prefix_at` (zero-copy ZigZag prefix decode at a byte `offset`), `decode_exact`, `decode_signed_exact`, `encode_list`, `decode_list`, `encode_signed_list`, `decode_signed_list`, `encode_bytes_framed` (length-prefixed byte payload), `decode_bytes_framed_at` (zero-copy framed byte decode at `offset`), `decode_bytes_framed`, `encode_str_framed` (length-prefixed UTF-8 string), `decode_str_framed_at` (framed UTF-8 decode at `offset`, `[Frame(Failure), BadUtf8]`), `decode_str_framed`, `count_list` (counts canonical varints in a buffer without allocating), `zigzag_encode` (`I64 -> U64`), `zigzag_decode` (`U64 -> I64`), `encoded_bytes_framed_len` (non-allocating byte length of `encode_bytes_framed`), `encoded_str_framed_len` (non-allocating byte length of `encode_str_framed`), `is_valid_list` (`List(U8) -> Bool`, checks contiguous canonical unsigned varints), `skip_prefix_at` (advances past one canonical varint at `offset`), `decode_bytes_framed_exact` (standalone length-delimited bytes, rejecting trailing bytes), `decode_str_framed_exact` (standalone length-delimited UTF-8 string, rejecting trailing bytes), `is_canonical_exact` (`List(U8) -> Bool`, exactly one canonical unsigned varint with no trailing bytes).
- [`FrameDelta`](FrameDelta.roc)
  - Types: `Edit := { index : U64, byte : U8 }`, `Envelope := { size : U64, edits : List(Edit) }`, `Failure := [LengthMismatch, OverBudget, Malformed]`, `Storage := [Raw, Sparse]`, `Measurement := { raw_bytes : U64, sparse_bytes : U64, changed : U64, smaller : Storage }`, `WindowFailure := [InvalidDelta(Failure), Outside]`.
  - Functions: `between`, `apply`, `reverse_edits`, `encode`, `decode`, `apply_envelope`, `decode_and_apply`, `measure_between`, `encoded_len`, `is_noop`, `changed_count`, `invert`, `compose`, `encode_between`, `apply_window`, `decode_and_apply_window`, `envelope_is_noop` (true when an envelope has no replacements), `envelope_wire_len` (`5 + 3 * len(edits)`), `prefers_sparse` (true when sparse delta encoding is strictly smaller than raw), `bytes_saved` (bytes saved relative to raw storage, `0` when raw is smaller or equal).
- [`ByteHeader`](ByteHeader.roc)
  - Constants: `max_u16` (`65535`), `max_u32` (`4294967295`).
  - Functions: `encode_u16_le`, `encode_u16_be`, `decode_u16_le`, `decode_u16_be`, `encode_u32_le`, `encode_u32_be`, `decode_u32_le`, `decode_u32_be`.
- [`Checksum`](Checksum.roc)
  - Constants: `fletcher16_mod` (`255`), `adler32_mod` (`65521`).
  - Functions: `fletcher16`, `verify_fletcher16`, `adler32`, `verify_adler32`.

## Binary framing and checksums

`ByteHeader` reads and writes fixed-width unsigned 16-bit and 32-bit values
in either byte order. `Checksum` computes and verifies Fletcher-16 and Adler-32.
The [consumer suite](tests/package.roc) exposes seven test modules:
[`Consumer`](tests/Consumer.roc) (17 `expect` assertions: truncated headers, mutated payloads, and RLE basics),
[`VarintConsumer`](tests/VarintConsumer.roc) (20 `expect` assertions),
[`DeltaConsumer`](tests/DeltaConsumer.roc) (43 `expect` assertions),
[`CheckpointConsumer`](tests/CheckpointConsumer.roc) (4 `expect` assertions),
[`ByteHeaderRle0629z`](tests/ByteHeaderRle0629z.roc) (6 `expect` assertions: framing and RLE windows),
[`CodecEdge1925z`](tests/CodecEdge1925z.roc) (7 `expect` assertions), and
[`FrameDeltaVarint0808z`](tests/FrameDeltaVarint0808z.roc) (6 `expect` assertions: canonical encodings, edit inversion, and malformed inputs).

## Testing

Run inline module `expect` checks (109 inline across [`Rle.roc`](Rle.roc) [39], [`Varint.roc`](Varint.roc) [35], [`FrameDelta.roc`](FrameDelta.roc) [14], [`ByteHeader.roc`](ByteHeader.roc) [12], and [`Checksum.roc`](Checksum.roc) [9]) and external consumer tests (103 across the 7 modules in [`tests/package.roc`](tests/package.roc); 212 total) from the repository root:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-codec/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-codec/tests/package.roc
```

## Host ABI & Platform Contract

- **Pure platform-neutral Roc library (`package.roc`):** Exports
  `[Rle, Varint, FrameDelta, ByteHeader, Checksum]` with zero external
  dependencies, zero host imports, zero `plaza_*` / `web_*` / `roc_*`
  callbacks, and no `wants` capability declarations.
- **Compatible guest platforms:** Consumable unchanged by guest programs
  targeting [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  ([Plaza ABI v1](../../examples/roc-world/ABI.md)),
  [`../../examples/roc-world/platform-pure.roc`](../../examples/roc-world/platform-pure.roc),
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  ([Web Wasm ABI v1](../../examples/roc-web-wasm/ABI.md)), or
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  ([`roc-stdio`](../../examples/roc-stdio/README.md)), without altering guest
  `wants` capability negotiation
  ([`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md),
  [`ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)).

## Scheduled CI & Fleet Registry

- **Canonical schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- **Scheduled `pkgs/id` workflows:**
  - [`id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *`)
  - [`id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *`)
