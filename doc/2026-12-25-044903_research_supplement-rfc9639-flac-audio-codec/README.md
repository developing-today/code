# Research Supplement: RFC 9639 -- Free Lossless Audio Codec (FLAC)

- **Batch**: `21513-b663` (`code-producer-seat`)
- **Track / Cells**: Track D (`D877-D879`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: IETF RFC 9639, _Free Lossless Audio Codec (FLAC)_ (Standards Track, December 2024) -- https://www.rfc-editor.org/info/rfc9639/
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`); awaiting integrator review and source-link verification.

## 1. Scope and Specification Summary

RFC 9639 standardizes the Free Lossless Audio Codec (FLAC) bitstream format and its streamable subset for lossless compression of digital audio signals.

Core structural and integrity features specified in RFC 9639:

- **Four subframe signal-modeling methods**:
  1. _Verbatim_: Stores raw samples directly when correlation is low (distinct from zero-order fixed prediction because residual coding is bypassed).
  2. _Constant_: Stores a single sample value for pure DC / digital silence.
  3. _Fixed predictor_: Uses one of five predefined predictors extrapolating from prior samples without storing predictor coefficients (Section 9.2.5).
  4. _Linear predictor_: Uses past samples plus transmitted predictor coefficients, coefficient precision, and prediction right shift to model complex waveforms (Section 9.2.6).
- **Mandatory `streaminfo` metadata block**: MUST appear as the first metadata block (and at most once per stream), carrying sample rate, channel count, total samples, block-size bounds (minimum and maximum block sizes MUST lie in `16..65535`), and a 128-bit MD5 checksum of the unencoded audio data (0 if unknown) so decoders can detect decoded-audio corruption even when the bitstream syntax is valid.
- **Vorbis comment metadata block**: At most one Vorbis comment block is permitted per FLAC file, storing a vendor string and UTF-8 `NAME=VALUE` fields each prefixed by a 4-byte little-endian unsigned length without null terminators.
- **Sync-code and buffering discipline**: Unary-coded numbers are constrained to avoid emulating the frame sync code, and per-subframe headers specify prediction order and residual coding parameters.

## 2. Architectural Relevance to `developing-today/code` (`pkgs/id`)

For `pkgs/id` media attachments, lossless audio assets in Roc/Launchpad apps, and content-addressed integrity verification:

1. **Strict metadata-block validation**: Parsers inspecting uploaded FLAC blobs should enforce single-`streaminfo`-first ordering, `16..65535` block-size bounds, and at-most-one Vorbis comment block with bounds-checked 4-byte little-endian lengths.
2. **End-to-end decoded-payload integrity**: FLAC's separation of bitstream framing validity from the `streaminfo` decoded-sample checksum illustrates a useful pattern for verifying decoded media integrity independently of container transport hashes.

## 3. Verification and Follow-Up Checklist

- Confirm https://www.rfc-editor.org/info/rfc9639/ resolves and matches the December 2024 Standards Track specification.
- Ensure no forbidden auto-closing issue tokens appear in commit messages or prose.
- Track FLAC header/metadata validation rules for media attachment inspection under `#21513`.
