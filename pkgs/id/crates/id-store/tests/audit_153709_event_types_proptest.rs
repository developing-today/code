//! Property-based tests for `id_store::event_types` (issue #4405).
//!
//! Covers `Chain::encode`/`Chain::decode` binary framing and error handling,
//! `Block::key`/`Block::encode`/`Block::decode` round-trips, `Block::is_active`
//! exclusive expiry boundary, `be_u64`/`seq_num`/`hash_of` codecs, and
//! `Refusal::reason`/`Ingest::reason` exhaustive mapping invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use p2panda_core::{Hash, SeqNum};
use proptest::prelude::*;

use id_core::rejection::Reason;
use id_store::event_types::{
    Block, BlockKind, Chain, FILE_NAME, Ingest, Refusal, StoreError, be_u64, corrupt, hash_of,
    seq_num,
};

fn valid_block_kind_strategy() -> impl Strategy<Value = BlockKind> {
    let kinds: Vec<BlockKind> = (0_u8..=u8::MAX)
        .filter_map(BlockKind::from_tag)
        .collect();
    prop::sample::select(kinds)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn chain_encode_decode_round_trips_and_rejects_bad_length_or_flag(
        next_seq_raw in 0_u64..1_000_000_u64,
        head_bytes in any::<[u8; 32]>(),
        frozen in any::<bool>(),
        bad_flag in 2_u8..=u8::MAX,
        bad_len in prop::collection::vec(any::<u8>(), 0..=80),
    ) {
        prop_assert_eq!(FILE_NAME, "events.redb");
        let next_seq = SeqNum::try_from(next_seq_raw).unwrap();
        let head = (next_seq_raw > 0).then(|| Hash::from_bytes(head_bytes));
        let chain = Chain {
            next_seq,
            head,
            frozen,
        };

        let encoded = chain.encode();
        prop_assert_eq!(encoded.len(), 41);
        let decoded = Chain::decode(&encoded).unwrap();
        prop_assert_eq!(decoded, chain);

        // Corrupt frozen byte (>= 2) must fail with StoreError::Corrupt.
        let mut corrupt_flag = encoded;
        corrupt_flag[40] = bad_flag;
        prop_assert!(matches!(
            Chain::decode(&corrupt_flag),
            Err(StoreError::Corrupt(_))
        ));

        // Any slice length != 41 must fail with StoreError::Corrupt.
        if bad_len.len() != 41 {
            prop_assert!(matches!(
                Chain::decode(&bad_len),
                Err(StoreError::Corrupt(_))
            ));
        }
    }

    #[test]
    fn block_round_trips_enforces_exclusive_expiry_and_rejects_corruption(
        kind in valid_block_kind_strategy(),
        blocked_value in prop::collection::vec(any::<u8>(), 0..=64),
        added_at_ms in any::<u64>(),
        reason in "[^\0]{0,128}",
        expires_at_ms in prop::option::of(any::<u64>()),
        now_ms in any::<u64>(),
        bad_expiry_flag in 2_u8..=u8::MAX,
    ) {
        let block = Block {
            kind,
            value: blocked_value,
            added_at_ms,
            reason,
            expires_at_ms,
        };

        // Exclusive expiry: None is always active; Some(t) is active iff t > now_ms.
        let expected_active = expires_at_ms.is_none_or(|t| t > now_ms);
        prop_assert_eq!(block.is_active(now_ms), expected_active);
        if let Some(t) = expires_at_ms {
            prop_assert!(!block.is_active(t));
            if t > 0 {
                prop_assert!(block.is_active(t - 1));
            }
        }

        let key = block.key();
        let value = block.encode();
        prop_assert_eq!(key[0], kind.tag());
        prop_assert_eq!(Block::decode(&key, &value).unwrap(), block);

        // Empty key rejected.
        prop_assert!(matches!(
            Block::decode(&[], &value),
            Err(StoreError::Corrupt(_))
        ));

        // Unknown kind tag rejected.
        if let Some(unknown_tag) = (0_u8..=u8::MAX).find(|t| BlockKind::from_tag(*t).is_none()) {
            let mut bad_key = key.clone();
            bad_key[0] = unknown_tag;
            prop_assert!(matches!(
                Block::decode(&bad_key, &value),
                Err(StoreError::Corrupt(_))
            ));
        }

        // Truncated value (< 21 bytes) rejected.
        prop_assert!(matches!(
            Block::decode(&key, &value[..20]),
            Err(StoreError::Corrupt(_))
        ));

        // Bad expiry flag (>= 2) rejected.
        let mut bad_flag_val = value.clone();
        bad_flag_val[8] = bad_expiry_flag;
        prop_assert!(matches!(
            Block::decode(&key, &bad_flag_val),
            Err(StoreError::Corrupt(_))
        ));

        // Extra trailing byte mismatches declared reason_len and is rejected.
        let mut extra_val = value;
        extra_val.push(0x21);
        prop_assert!(matches!(
            Block::decode(&key, &extra_val),
            Err(StoreError::Corrupt(_))
        ));

        // Invalid UTF-8 in reason is rejected.
        let mut invalid_utf8 = Vec::with_capacity(23);
        invalid_utf8.extend_from_slice(&added_at_ms.to_be_bytes());
        invalid_utf8.push(0);
        invalid_utf8.extend_from_slice(&0_u64.to_be_bytes());
        invalid_utf8.extend_from_slice(&2_u32.to_be_bytes());
        invalid_utf8.extend_from_slice(&[0xFF, 0xFE]);
        prop_assert!(matches!(
            Block::decode(&key, &invalid_utf8),
            Err(StoreError::Corrupt(_))
        ));
    }

    #[test]
    fn primitive_codecs_and_reason_mappings_hold(
        num in any::<u64>(),
        hash_bytes in any::<[u8; 32]>(),
        author in any::<[u8; 32]>(),
        msg in ".{0,32}",
        short_bytes in prop::collection::vec(any::<u8>(), 0..=40),
    ) {
        prop_assert_eq!(be_u64(&num.to_be_bytes()).unwrap(), num);
        if short_bytes.len() != 8 {
            prop_assert!(matches!(be_u64(&short_bytes), Err(StoreError::Corrupt(_))));
        }

        let h = hash_of(&hash_bytes).unwrap();
        prop_assert_eq!(*h.as_bytes(), hash_bytes);
        if short_bytes.len() != 32 {
            prop_assert!(matches!(hash_of(&short_bytes), Err(StoreError::Corrupt(_))));
        }

        let seq = seq_num(num % 1_000_000).unwrap();
        prop_assert_eq!(u64::from(seq), num % 1_000_000);
        prop_assert!(matches!(corrupt(msg.clone()), StoreError::Corrupt(_)));

        prop_assert_eq!(Refusal::Malformed(msg.clone()).reason(), None);
        prop_assert_eq!(Refusal::Frozen.reason(), Some(Reason::Frozen));
        prop_assert_eq!(Refusal::WaitingFull.reason(), Some(Reason::Waiting));

        prop_assert_eq!(
            Ingest::Accepted { id: h, released: Vec::new() }.reason(),
            None
        );
        prop_assert_eq!(Ingest::Duplicate { id: h }.reason(), None);
        prop_assert_eq!(Ingest::Fork { author, seq }.reason(), None);
        prop_assert_eq!(Ingest::Waiting { id: h }.reason(), Some(Reason::Waiting));
        prop_assert_eq!(
            Ingest::Voided { id: h, released: Vec::new() }.reason(),
            Some(Reason::Voided)
        );
        prop_assert_eq!(
            Ingest::Refused(Refusal::Frozen).reason(),
            Some(Reason::Frozen)
        );
        prop_assert_eq!(
            Ingest::Refused(Refusal::Malformed(msg)).reason(),
            None
        );
    }
}
