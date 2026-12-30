#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_store::event_types` covering `Chain` and
//! `Block` binary round-trips, corruption rejection, `Block::is_active`
//! exclusive expiry semantics, `be_u64`/`hash_of`/`seq_num` helpers, and
//! `Refusal`/`Ingest` reason mapping.

use id_core::rejection::Reason;
use id_store::event_types::{
    Block, BlockKind, Chain, Ingest, Refusal, StoreError, be_u64, hash_of, seq_num,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn valid_block_kind_strategy() -> impl Strategy<Value = BlockKind> {
    let valid_kinds: Vec<BlockKind> = (0u8..=255).filter_map(BlockKind::from_tag).collect();
    prop::sample::select(valid_kinds)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn chain_encode_decode_roundtrip_and_invalid_frozen_flag_rejected(
        next_val in 0u64..1_000_000,
        head_bytes in prop::array::uniform32(any::<u8>()),
        frozen in any::<bool>(),
        bad_flag in 2u8..=255,
    ) {
        let next_seq = seq_num(next_val).unwrap();
        let head = if next_val == 0 {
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
        let decoded = Chain::decode(&encoded).unwrap();
        prop_assert_eq!(decoded, chain);

        // Corrupt frozen flag byte must return StoreError::Corrupt.
        let mut bad_row = encoded;
        bad_row[40] = bad_flag;
        prop_assert!(matches!(Chain::decode(&bad_row), Err(StoreError::Corrupt(_))));

        // Truncated row must return StoreError::Corrupt.
        prop_assert!(matches!(Chain::decode(&encoded[..40]), Err(StoreError::Corrupt(_))));
    }

    #[test]
    fn block_encode_decode_roundtrip_and_expiry_boundary_semantics(
        kind in valid_block_kind_strategy(),
        value in prop::collection::vec(any::<u8>(), 0..64),
        added_at_ms in any::<u64>(),
        reason in ".*",
        expires_at_ms in prop::option::of(any::<u64>()),
        probe_ms in any::<u64>(),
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
        let decoded = Block::decode(&key, &encoded).unwrap();
        prop_assert_eq!(&decoded, &block);

        // Exclusive expiry: permanent is always active; timed is active iff expiry > now_ms.
        match expires_at_ms {
            None => prop_assert!(block.is_active(probe_ms)),
            Some(expiry) => {
                prop_assert!(!block.is_active(expiry));
                if expiry > 0 {
                    prop_assert!(block.is_active(expiry - 1));
                }
                prop_assert_eq!(block.is_active(probe_ms), expiry > probe_ms);
            }
        }
    }

    #[test]
    fn block_decode_rejects_empty_key_truncated_value_and_bad_expiry_flag(
        kind in valid_block_kind_strategy(),
        value in prop::collection::vec(any::<u8>(), 0..32),
        added_at_ms in any::<u64>(),
        reason in "[a-zA-Z0-9 _-]{0,32}",
        bad_flag in 2u8..=255,
    ) {
        let block = Block {
            kind,
            value,
            added_at_ms,
            reason,
            expires_at_ms: Some(added_at_ms),
        };
        let key = block.key();
        let encoded = block.encode();

        prop_assert!(matches!(Block::decode(&[], &encoded), Err(StoreError::Corrupt(_))));
        prop_assert!(matches!(Block::decode(&key, &encoded[..20]), Err(StoreError::Corrupt(_))));

        let mut bad_flag_buf = encoded.clone();
        bad_flag_buf[8] = bad_flag;
        prop_assert!(matches!(Block::decode(&key, &bad_flag_buf), Err(StoreError::Corrupt(_))));

        let mut extra_byte_buf = encoded;
        extra_byte_buf.push(0x00);
        prop_assert!(matches!(Block::decode(&key, &extra_byte_buf), Err(StoreError::Corrupt(_))));
    }

    #[test]
    fn primitive_decoders_and_ingest_reason_invariants(
        val in any::<u64>(),
        raw_hash in prop::array::uniform32(any::<u8>()),
        wrong_len_u64 in prop::collection::vec(any::<u8>(), 0..8),
        wrong_len_hash in prop::collection::vec(any::<u8>(), 0..32),
        msg in "[a-z ]{1,20}",
    ) {
        prop_assert_eq!(be_u64(&val.to_be_bytes()).unwrap(), val);
        prop_assert!(matches!(be_u64(&wrong_len_u64), Err(StoreError::Corrupt(_))));

        let h = hash_of(&raw_hash).unwrap();
        prop_assert_eq!(h, Hash::from_bytes(raw_hash));
        prop_assert!(matches!(hash_of(&wrong_len_hash), Err(StoreError::Corrupt(_))));

        prop_assert_eq!(Refusal::Malformed(msg.clone()).reason(), None);
        prop_assert_eq!(Refusal::Frozen.reason(), Some(Reason::Frozen));
        prop_assert_eq!(Refusal::WaitingFull.reason(), Some(Reason::Waiting));

        prop_assert_eq!(Ingest::Accepted { id: h, released: Vec::new() }.reason(), None);
        prop_assert_eq!(Ingest::Duplicate { id: h }.reason(), None);
        prop_assert_eq!(Ingest::Waiting { id: h }.reason(), Some(Reason::Waiting));
        prop_assert_eq!(Ingest::Voided { id: h, released: Vec::new() }.reason(), Some(Reason::Voided));
        prop_assert_eq!(Ingest::Refused(Refusal::Malformed(msg)).reason(), None);
        prop_assert_eq!(Ingest::Refused(Refusal::Frozen).reason(), Some(Reason::Frozen));
    }
}
