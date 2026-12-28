//! Property-based audit tests for `id_store::event_types` (slice 114344).
//!
//! Validates `Chain` and `Block` binary encode/decode round-trips, exclusive
//! expiry enforcement (`Block::is_active`), fail-closed corruption handling on
//! truncated/malformed/bad-flag/non-UTF-8 rows, and `be_u64`/`hash_of`/`Ingest`
//! reason mapping invariants.
//!
//! Refs #3950, #4405, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::rejection::Reason;
use id_store::event_types::{
    Block, BlockKind, Chain, Ingest, Refusal, StoreError, be_u64, hash_of, seq_num,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn arb_block_kind() -> impl Strategy<Value = BlockKind> {
    prop_oneof![
        Just(BlockKind::PeerKey),
        Just(BlockKind::Ip),
        Just(BlockKind::TopicTag),
    ]
}

proptest! {
    #[test]
    fn chain_encode_decode_roundtrip_and_corruption_rejection(
        seq in 0u64..=1_000_000u64,
        head_bytes in prop::array::uniform32(any::<u8>()),
        frozen in any::<bool>(),
        bad_flag in 2u8..=u8::MAX,
    ) {
        let next_seq = seq_num(seq).unwrap();
        let head = if seq == 0 {
            None
        } else {
            Some(Hash::from_bytes(head_bytes))
        };
        let chain = Chain {
            next_seq,
            head,
            frozen,
        };
        let encoded = chain.encode();
        prop_assert_eq!(encoded.len(), 41);
        prop_assert_eq!(Chain::decode(&encoded).unwrap(), chain);

        // Wrong length fails with StoreError::Corrupt.
        prop_assert!(matches!(Chain::decode(&encoded[..40]), Err(StoreError::Corrupt(_))));
        let mut longer = encoded.to_vec();
        longer.push(0);
        prop_assert!(matches!(Chain::decode(&longer), Err(StoreError::Corrupt(_))));

        // Invalid frozen flag (>= 2) fails with StoreError::Corrupt.
        let mut bad_row = encoded;
        bad_row[40] = bad_flag;
        prop_assert!(matches!(Chain::decode(&bad_row), Err(StoreError::Corrupt(_))));
    }

    #[test]
    fn block_encode_decode_roundtrip_expiry_and_corruption_rejection(
        kind in arb_block_kind(),
        value in prop::collection::vec(any::<u8>(), 0..=48),
        added_at_ms in any::<u64>(),
        reason in "[a-zA-Z0-9 _:-]{0,64}",
        expires_at_ms in prop::option::of(any::<u64>()),
        now_ms in any::<u64>(),
        bad_expiry_flag in 2u8..=u8::MAX,
    ) {
        let block = Block {
            kind,
            value,
            added_at_ms,
            reason,
            expires_at_ms,
        };

        // Exclusive expiry boundary: active iff permanent or expiry > now_ms.
        let expected_active = expires_at_ms.map_or(true, |exp| exp > now_ms);
        prop_assert_eq!(block.is_active(now_ms), expected_active);
        if let Some(exp) = expires_at_ms {
            prop_assert!(!block.is_active(exp));
        }

        let key = block.key();
        let encoded = block.encode();
        let decoded = Block::decode(&key, &encoded).unwrap();
        prop_assert_eq!(decoded, block);

        // Empty key fails.
        prop_assert!(matches!(Block::decode(&[], &encoded), Err(StoreError::Corrupt(_))));

        // Truncated value (< 21 bytes) fails.
        prop_assert!(matches!(Block::decode(&key, &encoded[..20]), Err(StoreError::Corrupt(_))));

        // Bad expiry flag (>= 2) fails.
        let mut bad_flag_val = encoded.clone();
        bad_flag_val[8] = bad_expiry_flag;
        prop_assert!(matches!(Block::decode(&key, &bad_flag_val), Err(StoreError::Corrupt(_))));

        // Trailing extra byte breaks exact reason_len check.
        let mut extra_val = encoded.clone();
        extra_val.push(b'x');
        prop_assert!(matches!(Block::decode(&key, &extra_val), Err(StoreError::Corrupt(_))));

        // Invalid UTF-8 in reason fails.
        let mut bad_utf8 = encoded[..21].to_vec();
        bad_utf8[17..21].copy_from_slice(&2u32.to_be_bytes());
        bad_utf8.extend_from_slice(&[0xFF, 0xFE]);
        prop_assert!(matches!(Block::decode(&key, &bad_utf8), Err(StoreError::Corrupt(_))));
    }

    #[test]
    fn primitive_decoders_and_ingest_reason_mapping(
        n in any::<u64>(),
        digest in prop::array::uniform32(any::<u8>()),
        msg in "[a-z ]{0,24}",
    ) {
        prop_assert_eq!(be_u64(&n.to_be_bytes()).unwrap(), n);
        prop_assert!(matches!(be_u64(&[0u8; 7]), Err(StoreError::Corrupt(_))));
        prop_assert_eq!(hash_of(&digest).unwrap(), Hash::from_bytes(digest));
        prop_assert!(matches!(hash_of(&[0u8; 31]), Err(StoreError::Corrupt(_))));

        let id = Hash::from_bytes(digest);
        prop_assert_eq!(Refusal::Malformed(msg.clone()).reason(), None);
        prop_assert_eq!(Refusal::Frozen.reason(), Some(Reason::Frozen));
        prop_assert_eq!(Refusal::WaitingFull.reason(), Some(Reason::Waiting));
        prop_assert_eq!(Ingest::Waiting { id }.reason(), Some(Reason::Waiting));
        prop_assert_eq!(Ingest::Voided { id, released: vec![] }.reason(), Some(Reason::Voided));
        prop_assert_eq!(Ingest::Accepted { id, released: vec![] }.reason(), None);
        prop_assert_eq!(Ingest::Duplicate { id }.reason(), None);
        prop_assert_eq!(Ingest::Refused(Refusal::Malformed(msg)).reason(), None);
    }
}
