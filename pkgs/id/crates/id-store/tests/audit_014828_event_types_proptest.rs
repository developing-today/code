//! Property-based audit suite for `id_store::event_types` (run 014828).
//!
//! Audited module: `pkgs/id/crates/id-store/src/event_types.rs`
//! Refs #4405, #3950, #20785

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::rejection::Reason;
use id_store::event_types::{
    Block, BlockKind, Chain, Ingest, Refusal, StoreError, be_u64, corrupt, hash_of, seq_num,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn block_kind_strategy() -> impl Strategy<Value = BlockKind> {
    prop_oneof![
        Just(BlockKind::PeerKey),
        Just(BlockKind::Ip),
        Just(BlockKind::TopicTag),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `Block::key` + `Block::encode` round-trip through `Block::decode`, and
    /// `Block::is_active` enforces exclusive expiry (`expiry > now_ms`).
    #[test]
    fn block_encode_decode_and_exclusive_expiry_invariants(
        kind in block_kind_strategy(),
        value in prop::collection::vec(any::<u8>(), 0..48),
        added_at_ms in any::<u64>(),
        expires_at_ms in prop::option::of(any::<u64>()),
        reason in "[a-zA-Z0-9 _.,:-]{0,64}",
        now_ms in any::<u64>(),
        bad_flag in 2u8..=u8::MAX,
    ) {
        let block = Block {
            kind,
            value,
            added_at_ms,
            reason,
            expires_at_ms,
        };
        let key = block.key();
        let encoded = block.encode();
        let decoded = Block::decode(&key, &encoded).expect("valid block decode");
        prop_assert_eq!(&decoded, &block);

        // Exclusive expiry boundary
        let expected_active = expires_at_ms.is_none_or(|exp| exp > now_ms);
        prop_assert_eq!(block.is_active(now_ms), expected_active);
        if let Some(exp) = expires_at_ms {
            prop_assert!(!block.is_active(exp));
        }

        // Empty key fails with Corrupt
        prop_assert!(matches!(Block::decode(&[], &encoded), Err(StoreError::Corrupt(_))));

        // Truncated value fails with Corrupt
        prop_assert!(matches!(Block::decode(&key, &encoded[..20]), Err(StoreError::Corrupt(_))));

        // Invalid expiry flag (>= 2) fails with Corrupt
        let mut bad_expiry = encoded.clone();
        bad_expiry[8] = bad_flag;
        prop_assert!(matches!(Block::decode(&key, &bad_expiry), Err(StoreError::Corrupt(_))));

        // Trailing extra byte fails reason length check
        let mut trailing = encoded.clone();
        trailing.push(0x20);
        prop_assert!(matches!(Block::decode(&key, &trailing), Err(StoreError::Corrupt(_))));

        // Invalid UTF-8 in reason fails with Corrupt
        let mut bad_utf8 = encoded[..17].to_vec();
        bad_utf8.extend_from_slice(&2u32.to_be_bytes());
        bad_utf8.extend_from_slice(&[0xFF, 0xFE]);
        prop_assert!(matches!(Block::decode(&key, &bad_utf8), Err(StoreError::Corrupt(_))));
    }

    /// `Chain::encode` / `Chain::decode` round-trips valid chains and fails closed on
    /// bad lengths and invalid frozen flags.
    #[test]
    fn chain_roundtrip_and_primitive_decoders(
        seq in 0u64..=10_000_000,
        head_bytes in prop::array::uniform32(any::<u8>()),
        frozen in any::<bool>(),
        bad_flag in 2u8..=u8::MAX,
    ) {
        let next_seq = seq_num(seq).expect("valid seq_num");
        let head = if seq == 0 { None } else { Some(Hash::from_bytes(head_bytes)) };
        let chain = Chain { next_seq, head, frozen };
        let encoded = chain.encode();
        prop_assert_eq!(encoded.len(), 41);
        prop_assert_eq!(Chain::decode(&encoded).expect("valid chain decode"), chain);

        prop_assert_eq!(be_u64(&encoded[..8]).expect("be_u64"), seq);
        prop_assert!(matches!(be_u64(&encoded[..7]), Err(StoreError::Corrupt(_))));

        prop_assert_eq!(hash_of(&head_bytes).expect("hash_of"), Hash::from_bytes(head_bytes));
        prop_assert!(matches!(hash_of(&head_bytes[..31]), Err(StoreError::Corrupt(_))));

        let mut bad_frozen = encoded;
        bad_frozen[40] = bad_flag;
        prop_assert!(matches!(Chain::decode(&bad_frozen), Err(StoreError::Corrupt(_))));
    }

    /// `Ingest::reason` and `Refusal::reason` map each variant to the exact `Reason`
    /// and `corrupt()` yields `StoreError::Corrupt`.
    #[test]
    fn ingest_and_refusal_reason_mapping(
        id_bytes in prop::array::uniform32(any::<u8>()),
        author in prop::array::uniform32(any::<u8>()),
        seq in 0u64..=10_000,
        msg in "[a-z0-9 ]{0,32}",
    ) {
        let id = Hash::from_bytes(id_bytes);
        let seq = seq_num(seq).expect("valid seq");

        prop_assert_eq!(Refusal::Malformed(msg.clone()).reason(), None);
        prop_assert_eq!(Refusal::Frozen.reason(), Some(Reason::Frozen));
        prop_assert_eq!(Refusal::WaitingFull.reason(), Some(Reason::Waiting));

        prop_assert_eq!(Ingest::Accepted { id, released: vec![] }.reason(), None);
        prop_assert_eq!(Ingest::Duplicate { id }.reason(), None);
        prop_assert_eq!(Ingest::Fork { author, seq }.reason(), None);
        prop_assert_eq!(Ingest::Waiting { id }.reason(), Some(Reason::Waiting));
        prop_assert_eq!(Ingest::Voided { id, released: vec![] }.reason(), Some(Reason::Voided));
        prop_assert_eq!(Ingest::Refused(Refusal::Frozen).reason(), Some(Reason::Frozen));
        prop_assert_eq!(Ingest::Refused(Refusal::WaitingFull).reason(), Some(Reason::Waiting));
        prop_assert_eq!(Ingest::Refused(Refusal::Malformed(msg.clone())).reason(), None);

        prop_assert!(matches!(corrupt(msg), StoreError::Corrupt(_)));
    }
}
