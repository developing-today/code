# Keep the signed-record profile separate from streaming codecs

Decision for the Smile question in
[#27646](https://github.com/developing-today/code/issues/27646), using the
[Smile supplement](../../20261214203900_research_supplement-smile-binary-json-data-format/README.md).

**Skip Smile for the existing signed ID/Atlas record profile.** That profile
uses a deliberately narrow deterministic CBOR model and strict decoding in
[`pkgs/id/crates/id-core/src/canonical_cbor.rs`](../../../pkgs/id/crates/id-core/src/canonical_cbor.rs)
(`Value`, `CborError`, `encode_canonical`, `decode_canonical`, and
`validate_record`). Shortest integer and length encodings, sorted unique
encoded map keys (text or integer keys only; text-only for validated records),
a closed value model (`Null`, `Bool`, `UInt(u64)`, `Int(i64)`, `Bytes`,
`Text`, `Array`, `Map` — rejecting floats, CBOR tags, and indefinite-length
items), and a fixed nesting cap (`MAX_NESTING_DEPTH = 64`) make the bytes
stable, not merely their decoded meaning. A streaming codec that preserves
analogous data does not preserve the signed bytes or their identity. Never
decode and re-encode a published signed artifact to make it validate against
a different profile.

This is not a claim that all of ID uses CBOR. The shell contract, for
example, has a distinct negotiated binary screen patch path in
[`pkgs/id/crates/id-core/src/screen_codec.rs`](../../../pkgs/id/crates/id-core/src/screen_codec.rs);
the signed directory replica log has its own outer JSONL and typed-body
verification in
[`pkgs/id/crates/id-directory/src/directory_log.rs`](../../../pkgs/id/crates/id-directory/src/directory_log.rs).
Neither determines the encoding for signed ID/Atlas records.

If a named Jackson-based importer eventually needs Smile, review it as an
explicit versioned input adapter, not as a replacement signer or an automatic
fallback on the signed-record path. Keep the original transport bytes and
source provenance separate from normalized data; emit a new record under
the established profile after ordinary validation and admission. Require an
actual consumer, declared format/version, and a measured batch-size and
latency case before adding the dependency.

The checked-in canonical CBOR oracle tests under `pkgs/id/crates/id-core/tests/`
— including
[`cbor_oracle_map_key_canonical_sort.rs`](../../../pkgs/id/crates/id-core/tests/cbor_oracle_map_key_canonical_sort.rs),
[`cbor_oracle_keys_out_of_order_err.rs`](../../../pkgs/id/crates/id-core/tests/cbor_oracle_keys_out_of_order_err.rs),
[`cbor_oracle_duplicate_map_key_err.rs`](../../../pkgs/id/crates/id-core/tests/cbor_oracle_duplicate_map_key_err.rs),
[`cbor_oracle_non_shortest_int_err.rs`](../../../pkgs/id/crates/id-core/tests/cbor_oracle_non_shortest_int_err.rs),
[`cbor_oracle_indefinite_length_err.rs`](../../../pkgs/id/crates/id-core/tests/cbor_oracle_indefinite_length_err.rs),
[`cbor_oracle_unsupported_float_tag_err.rs`](../../../pkgs/id/crates/id-core/tests/cbor_oracle_unsupported_float_tag_err.rs),
[`cbor_oracle_max_nesting_depth_err.rs`](../../../pkgs/id/crates/id-core/tests/cbor_oracle_max_nesting_depth_err.rs),
and
[`cbor_oracle_validate_record_critical.rs`](../../../pkgs/id/crates/id-core/tests/cbor_oracle_validate_record_critical.rs)
— are the relevant byte-level witness for the current profile. They do not
benchmark Smile or verify a new adapter.
