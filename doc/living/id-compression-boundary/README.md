# Keep archive framing and session compression separate

Decision for the compression slice of
[#27734](https://github.com/developing-today/code/issues/27734), using the
[Zstandard dictionary supplement](../../2026-12-12T03-51-00Z_research_supplement-zstd-dictionary-compression-rfc8878-rfc9842-blobs/README.md).

- **Portable presentation archive:** `pkgs/id/crates/id-web/src/presentation.rs`
  (`build_bundle`) emits `.tar.zst` by default (`BundleFormat::TarZst`,
  `application/zstd`) via `zstd_raw(&tar(&files)?)` — a ustar archive wrapped
  in a single Zstandard frame (`0xFD2F_B528`, frame header `0b1110_0000`) of
  raw blocks (block type `0`) — and also supports uncompressed stored `.zip`
  archives (`BundleFormat::Zip` via `?format=zip`, `zip(&files)`). Both
  containers are valid and round-tripped by `zip_and_tar_zst_round_trip`,
  but neither compresses the bytes or requires a dictionary. Measuring the
  suffix or content type by itself cannot establish size savings.
- **Live shell patches:** shell revision 16 negotiates compressed MessagePack
  screen patches on byte-capable transports via
  `pkgs/id/crates/id-core/src/screen_codec.rs` (`SCREEN_CODEC_VERSION = 1`
  plain, `SCREEN_CODEC_VERSION_COMPRESSED = 2` envelope
  `{version: 2, compression, payload}` with `COMPRESSION_NONE = 0` and
  `COMPRESSION_DEFLATE = 1` raw RFC 1951 DEFLATE for
  `DecompressionStream("deflate-raw")`, bounded by
  `MAX_SCREEN_FRAME_BYTES = 1024 * 1024`). `encode_view_patch_compressed`
  emits the version-2 envelope only when the complete compressed frame is
  smaller than the version-1 frame, falling back to version 1 otherwise, and
  unknown compression IDs fail with `ScreenCodecError::UnsupportedCompression`
  (covered by `screen_codec_compressed_large_shrinks_tests.rs`,
  `screen_codec_compressed_small_noop_tests.rs`,
  `screen_codec_v2_compression_none_tests.rs`, and
  `screen_codec_v2_unsupported_compression_tests.rs`). Neither the archive
  extension nor the HTTP dictionary proposal changes that wire contract.

**Defer adopting a dictionary.** First identify a closed corpus and compare
raw and current applicable compression against a pinned dictionary on the
same bytes. Include dictionary download/cache cost, cold browser startup,
decoder memory and CPU, bytes on the wire, and p95 for both small and large
payloads. Report the case where the client does not have the dictionary, and
make sure historical artifacts can still be read without a network fetch.
Require explicit negotiation for a future transport version, rather than
reusing a flag that already means DEFLATE. Eligibility to cache or reuse
content never follows from compression or from the dictionary.

This is an evidence plan, not a measured ratio, new decoder, or release
proposal.
