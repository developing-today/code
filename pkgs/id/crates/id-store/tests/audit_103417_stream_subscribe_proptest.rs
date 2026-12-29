#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_store::stream_subscribe` (run 103417).
//!
//! Covers `StreamCursor` genesis invariants, canonical CBOR encoding/decoding
//! roundtrips, genesis/record-ID mismatch rejection, and `SubscriberContext`
//! tenant-scope length bounds.

use id_store::id_shape::{ContentId, HashProfile};
use id_store::signed_envelope::MAX_LABEL_BYTES;
use id_store::stream_record::{ChunkRecordId, NamespaceId};
use id_store::stream_subscribe::{
    SUBSCRIBE_FORMAT_VERSION, StreamCursor, SubscribeError, SubscriberContext,
};
use proptest::prelude::*;

fn arb_chunk_record_id() -> impl Strategy<Value = ChunkRecordId> {
    proptest::collection::vec(any::<u8>(), 0..64).prop_map(|bytes| {
        let cid = ContentId::of_bytes(HashProfile::RawBlake3_256, &bytes).unwrap();
        ChunkRecordId::from_content_id(cid)
    })
}

proptest! {
    #[test]
    fn prop_stream_cursor_cbor_roundtrip_and_determinism(
        seq in 1u64..=u64::MAX,
        record_id in arb_chunk_record_id(),
    ) {
        let cursor = StreamCursor::new(seq, Some(record_id)).unwrap();
        prop_assert_eq!(cursor.sequence(), seq);
        prop_assert!(!cursor.is_genesis());
        prop_assert_eq!(cursor.record_id(), Some(record_id));

        let bytes_a = cursor.canonical_bytes().unwrap();
        let bytes_b = cursor.canonical_bytes().unwrap();
        prop_assert_eq!(&bytes_a, &bytes_b);

        let decoded = StreamCursor::decode(&bytes_a).unwrap();
        prop_assert_eq!(decoded, cursor);
    }

    #[test]
    fn prop_stream_cursor_rejects_genesis_discipline_violations(
        nonzero_seq in 1u64..=u64::MAX,
        record_id in arb_chunk_record_id(),
    ) {
        let zero_with_id = StreamCursor::new(0, Some(record_id));
        prop_assert!(matches!(zero_with_id, Err(SubscribeError::Malformed(_))));

        let nonzero_without_id = StreamCursor::new(nonzero_seq, None);
        prop_assert!(matches!(nonzero_without_id, Err(SubscribeError::Malformed(_))));
    }

    #[test]
    fn prop_subscriber_context_enforces_tenant_scope_bounds(
        scope in proptest::collection::vec(any::<u8>(), 0..=(MAX_LABEL_BYTES + 16)),
        ns_bytes in any::<[u8; 32]>(),
    ) {
        let ns = NamespaceId::new(ns_bytes);
        let result = SubscriberContext::new(scope.clone(), ns);
        if scope.is_empty() || scope.len() > MAX_LABEL_BYTES {
            prop_assert!(matches!(result, Err(SubscribeError::Malformed(_))));
        } else {
            let ctx = result.unwrap();
            prop_assert_eq!(ctx.tenant_scope(), scope.as_slice());
            prop_assert_eq!(ctx.namespace_id(), ns);
        }
    }
}

#[test]
fn genesis_cursor_roundtrips_and_format_version_is_one() {
    assert_eq!(SUBSCRIBE_FORMAT_VERSION, 1);
    let genesis = StreamCursor::genesis();
    assert!(genesis.is_genesis());
    assert_eq!(genesis.sequence(), 0);
    assert_eq!(genesis.record_id(), None);
    let bytes = genesis.canonical_bytes().unwrap();
    assert_eq!(StreamCursor::decode(&bytes).unwrap(), genesis);
}
