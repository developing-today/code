# Keep the signed-record profile separate from streaming codecs

Decision for the Smile question in
[#27646](https://github.com/developing-today/code/issues/27646), using the
[Smile supplement](../../20261214203900_research_supplement-smile-binary-json-data-format/README.md).

**Skip Smile for the existing signed ID/Atlas record profile.** That profile
uses a deliberately narrow deterministic CBOR model and strict decoding.
Shortest integer and length encodings, sorted unique encoded map keys,
and a closed value model make the bytes stable, not merely their decoded
meaning. A streaming codec that preserves analogous data does not preserve
the signed bytes or their identity. Never decode and re-encode a published
signed artifact to make it validate against a different profile.

This is not a claim that all of ID uses CBOR. The shell contract, for
example, has a distinct negotiated binary screen patch path; the signed
directory replica log has its own outer JSONL and typed-body verification.
Neither determines the encoding for signed ID/Atlas records.

If a named Jackson-based importer eventually needs Smile, review it as an
explicit versioned input adapter, not as a replacement signer or an automatic
fallback on the signed-record path. Keep the original transport bytes and
source provenance separate from normalized data; emit a new record under
the established profile after ordinary validation and admission. Require an
actual consumer, declared format/version, and a measured batch-size and
latency case before adding the dependency.

The checked-in canonical vectors and map-key-order test are the relevant
byte-level witness for the current profile. They do not benchmark Smile or
verify a new adapter.
