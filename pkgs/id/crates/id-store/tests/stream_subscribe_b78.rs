//! Integration contract tests for `id_store::stream_subscribe` (Batch 78, Refs #10192).
//!
//! ABI drift audit (2026-12-26): pure Rust integration contract tests for
//! `id_store::stream_subscribe` with no FFI exports or Roc platform ABI
//! surface (verified against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, and
//! `pkgs/id/examples/roc-stdio/platform.roc`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::id_shape::{ContentId, HashProfile};
use id_core::stream_record::{ChunkRecordId, NamespaceId};
use id_store::stream_subscribe::{
    SUBSCRIBE_FORMAT_VERSION, StreamCursor, SubscribeError, SubscriberContext,
};

#[test]
fn stream_cursor_genesis_and_canonical_roundtrip() {
    assert_eq!(SUBSCRIBE_FORMAT_VERSION, 1);

    let genesis = StreamCursor::genesis();
    assert_eq!(genesis.sequence(), 0);
    assert_eq!(genesis.record_id(), None);
    let genesis_bytes = genesis.canonical_bytes().unwrap();
    assert_eq!(StreamCursor::decode(&genesis_bytes).unwrap(), genesis);

    let rid =
        ChunkRecordId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [0x77u8; 32]));
    let cursor = StreamCursor::new(5, Some(rid)).unwrap();
    assert_eq!(cursor.sequence(), 5);
    assert_eq!(cursor.record_id(), Some(rid));
    let bytes = cursor.canonical_bytes().unwrap();
    assert_eq!(StreamCursor::decode(&bytes).unwrap(), cursor);

    // Non-zero sequence without record_id must fail.
    assert!(StreamCursor::new(1, None).is_err());
    assert!(StreamCursor::decode(b"corrupt").is_err());
}

#[test]
fn subscriber_context_and_error_classes() {
    let ns = NamespaceId::new([0x12u8; 32]);
    let ctx = SubscriberContext::new(b"tenant-scope-b78".to_vec(), ns).unwrap();
    assert_eq!(ctx.tenant_scope(), b"tenant-scope-b78");
    assert_eq!(ctx.namespace_id(), ns);

    // Empty tenant scope must be rejected.
    assert!(SubscriberContext::new(Vec::new(), ns).is_err());

    let err = SubscribeError::malformed("bad cursor");
    assert!(!err.class().is_empty());
    assert!(err.to_string().contains("bad cursor"));
}
