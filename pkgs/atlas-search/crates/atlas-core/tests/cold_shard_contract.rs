//! Contract tests for `atlas_core::cold_shard`.

use atlas_core::cold_shard::{
    unpack, CEILING_BYTES, FOOTER_SIZE, FORMAT_VERSION, MAGIC_HEADER, MAGIC_TRAILER,
    SPAN_CODEC_NONE, TARGET_BYTES, TIER_COLD, VECTOR_DTYPE,
};

#[test]
fn cold_shard_format_constants() {
    assert_eq!(MAGIC_HEADER, b"ATLASCLD");
    assert_eq!(MAGIC_TRAILER, b"ATLASEND");
    assert_eq!(FORMAT_VERSION, 1);
    assert_eq!(SPAN_CODEC_NONE, "none");
    assert_eq!(VECTOR_DTYPE, "f32le");
    assert_eq!(TIER_COLD, "cold");
    assert_eq!(FOOTER_SIZE, 136);
    assert!(TARGET_BYTES < CEILING_BYTES);
}

#[test]
fn unpack_rejects_truncated_and_bad_magic_bytes() {
    assert!(unpack(b"").is_err());
    assert!(unpack(b"ATLASCLD").is_err());
    let garbage = vec![0xFFu8; FOOTER_SIZE + 16];
    assert!(unpack(&garbage).is_err());
}
