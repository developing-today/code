//! Property-based audit tests for `id_store::stream_subscribe` (slice 114344).
//!
//! Validates `StreamCursor` genesis discipline, canonical CBOR round-trip
//! fidelity, fail-closed rejection on corrupted/truncated/unknown-field cursor
//! bytes, and `SubscriberContext` tenant-scope length boundaries.
//!
//! Refs #9083, #9123, #10246, #10274, #10282, #17999, #4405, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::MAX_LABEL_BYTES;
use id_core::stream_record::{ChunkRecordId, NamespaceId};
use id_store::stream_subscribe::{
    SUBSCRIBE_FORMAT_VERSION, StreamCursor, SubscribeError, SubscriberContext,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn cursor_genesis_discipline_and_canonical_cbor_roundtrip(
        seq in 1u64..=u64::MAX,
        digest in prop::array::uniform32(any::<u8>()),
        flip_idx in any::<usize>(),
    ) {
        let rec_id = ChunkRecordId::from_content_id(ContentId::new(
            HashProfile::RawBlake3_256,
            digest,
        ));

        // Genesis cursor: seq == 0 with None succeeds; seq == 0 with Some fails.
        let genesis = StreamCursor::new(0, None).unwrap();
        prop_assert_eq!(genesis, StreamCursor::genesis());
        prop_assert!(genesis.is_genesis());
        prop_assert_eq!(genesis.sequence(), 0);
        prop_assert_eq!(genesis.record_id(), None);
        let gen_bytes = genesis.canonical_bytes().unwrap();
        prop_assert_eq!(StreamCursor::decode(&gen_bytes).unwrap(), genesis);

        prop_assert!(matches!(
            StreamCursor::new(0, Some(rec_id)),
            Err(SubscribeError::Malformed(_))
        ));

        // Non-genesis cursor: seq > 0 with None fails; seq > 0 with Some succeeds.
        prop_assert!(matches!(
            StreamCursor::new(seq, None),
            Err(SubscribeError::Malformed(_))
        ));
        let cursor = StreamCursor::new(seq, Some(rec_id)).unwrap();
        prop_assert!(!cursor.is_genesis());
        prop_assert_eq!(cursor.sequence(), seq);
        prop_assert_eq!(cursor.record_id(), Some(rec_id));

        let bytes = cursor.canonical_bytes().unwrap();
        let decoded = StreamCursor::decode(&bytes).unwrap();
        prop_assert_eq!(decoded, cursor);

        // Truncated cursor bytes must fail closed.
        let truncated = &bytes[..bytes.len().saturating_sub(1)];
        prop_assert!(StreamCursor::decode(truncated).is_err());

        // Single-bit flip in CBOR bytes must either fail decode or produce a
        // distinct cursor (never silently round-trip to the original).
        let mut mutated = bytes.clone();
        let idx = flip_idx % mutated.len();
        mutated[idx] ^= 0x01;
        if let Ok(other) = StreamCursor::decode(&mutated) {
            prop_assert_ne!(other, cursor);
        }
    }

    #[test]
    fn cursor_rejects_unknown_critical_field_and_wrong_version(
        bad_version in 2u64..=100u64,
        extra_key in "[a-z]{4,10}",
    ) {
        prop_assume!(extra_key != "sequence" && extra_key != "record_id");

        // Wrong version must fail closed.
        let wrong_ver = encode_canonical(&Value::Map(vec![
            (Value::Text("sequence".to_owned()), Value::UInt(0)),
            (Value::Text("v".to_owned()), Value::UInt(bad_version)),
        ]))
        .unwrap();
        prop_assert!(StreamCursor::decode(&wrong_ver).is_err());

        // Unknown critical field must fail closed.
        let unknown_field = encode_canonical(&Value::Map(vec![
            (Value::Text(extra_key), Value::UInt(1)),
            (Value::Text("sequence".to_owned()), Value::UInt(0)),
            (
                Value::Text("v".to_owned()),
                Value::UInt(SUBSCRIBE_FORMAT_VERSION),
            ),
        ]))
        .unwrap();
        prop_assert!(StreamCursor::decode(&unknown_field).is_err());
    }

    #[test]
    fn subscriber_context_enforces_tenant_scope_bounds(
        scope_len in 1usize..=MAX_LABEL_BYTES,
        extra in 1usize..=32usize,
        ns_bytes in prop::array::uniform32(any::<u8>()),
    ) {
        let ns = NamespaceId::new(ns_bytes);
        let scope = vec![b's'; scope_len];
        let ctx = SubscriberContext::new(scope.clone(), ns).unwrap();
        prop_assert_eq!(ctx.tenant_scope(), scope.as_slice());
        prop_assert_eq!(ctx.namespace_id(), ns);

        // Empty tenant scope fails.
        prop_assert!(matches!(
            SubscriberContext::new(Vec::new(), ns),
            Err(SubscribeError::Malformed(_))
        ));

        // Overlong tenant scope (> MAX_LABEL_BYTES) fails.
        let over = vec![b's'; MAX_LABEL_BYTES + extra];
        prop_assert!(matches!(
            SubscriberContext::new(over, ns),
            Err(SubscribeError::Malformed(_))
        ));
    }
}
