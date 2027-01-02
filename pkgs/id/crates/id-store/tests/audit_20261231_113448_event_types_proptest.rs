//! Property-based audit tests for `id_store::event_types` (Pass 5 Batch 10).
//!
//! Covers event-store vocabulary types (#3950, #4405):
//! - `Chain::encode`/`Chain::decode` canonical round-trips and corruption rejection
//! - `Block::key`/`Block::encode`/`Block::decode` round-trips, exclusive expiry boundary
//!   (`is_active`), and malformed key/payload rejection
//! - `be_u64`, `seq_num`, and `hash_of` byte-level round-trips and length validation
//! - `Refusal::reason` and `Ingest::reason` exhaustive mapping invariants

use p2panda_core::Hash;
use proptest::prelude::*;

use id_core::rejection::Reason;
use id_store::event_types::{
    Block, BlockKind, Chain, FILE_NAME, Ingest, Refusal, StoreError, be_u64, corrupt, hash_of,
    seq_num,
};

fn err_case(err: impl std::fmt::Display) -> TestCaseError {
    TestCaseError::fail(err.to_string())
}

fn block_kind_strategy() -> impl Strategy<Value = BlockKind> {
    prop_oneof![
        Just(BlockKind::PeerKey),
        Just(BlockKind::Ip),
        Just(BlockKind::TopicTag),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn chain_encode_decode_roundtrip_and_corruption_rejection(
        next_seq in 0_u64..1_000_000_u64,
        head_bytes in any::<[u8; 32]>(),
        frozen in any::<bool>(),
        bad_flag in 2_u8..=255_u8,
        bad_len in (0_usize..80_usize).prop_filter("must not be 41", |len| *len != 41),
    ) {
        prop_assert_eq!(FILE_NAME, "events.redb");
        let next_seq = u32::try_from(next_seq).unwrap_or(u32::MAX);

        let head = if next_seq == 0 {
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
        let decoded = Chain::decode(&encoded).map_err(err_case)?;
        prop_assert_eq!(decoded, chain);

        let mut bad_flag_row = encoded;
        bad_flag_row[40] = bad_flag;
        prop_assert!(matches!(
            Chain::decode(&bad_flag_row),
            Err(StoreError::Corrupt(_))
        ));

        let wrong_len = vec![0_u8; bad_len];
        prop_assert!(matches!(
            Chain::decode(&wrong_len),
            Err(StoreError::Corrupt(_))
        ));
    }

    #[test]
    fn block_encode_decode_roundtrip_and_exclusive_expiry(
        kind in block_kind_strategy(),
        value in proptest::collection::vec(any::<u8>(), 0..=48),
        added_at_ms in any::<u64>(),
        reason in "[a-zA-Z0-9 _.,:/-]{0,96}",
        expires_at_ms in prop::option::of(any::<u64>()),
        now_ms in any::<u64>(),
        bad_expiry_flag in 2_u8..=255_u8,
    ) {
        let block = Block {
            kind,
            value,
            added_at_ms,
            reason,
            expires_at_ms,
        };

        // Exclusive expiry boundary check.
        let expected_active = expires_at_ms.is_none_or(|expiry| expiry > now_ms);
        prop_assert_eq!(block.is_active(now_ms), expected_active);
        if let Some(expiry) = expires_at_ms {
            prop_assert!(!block.is_active(expiry));
            if expiry > 0 {
                prop_assert!(block.is_active(expiry - 1));
            }
        } else {
            prop_assert!(block.is_active(u64::MAX));
        }

        let key = block.key();
        let encoded = block.encode();
        let decoded = Block::decode(&key, &encoded).map_err(err_case)?;
        prop_assert_eq!(&decoded, &block);

        // Empty key must fail with Corrupt.
        prop_assert!(matches!(
            Block::decode(&[], &encoded),
            Err(StoreError::Corrupt(_))
        ));

        // Bad expiry flag must fail with Corrupt.
        let mut bad_flag = encoded.clone();
        bad_flag[8] = bad_expiry_flag;
        prop_assert!(matches!(
            Block::decode(&key, &bad_flag),
            Err(StoreError::Corrupt(_))
        ));

        // Trailing garbage breaks exact reason length check.
        let mut trailing = encoded.clone();
        trailing.push(0xAA);
        prop_assert!(matches!(
            Block::decode(&key, &trailing),
            Err(StoreError::Corrupt(_))
        ));

        // Truncated header (< 21 bytes) must fail.
        prop_assert!(matches!(
            Block::decode(&key, &encoded[..20]),
            Err(StoreError::Corrupt(_))
        ));
    }

    #[test]
    fn block_decode_rejects_invalid_utf8_reason(
        kind in block_kind_strategy(),
        value in proptest::collection::vec(any::<u8>(), 1..=16),
    ) {
        let block = Block {
            kind,
            value,
            added_at_ms: 42,
            reason: "abcd".to_owned(),
            expires_at_ms: None,
        };
        let key = block.key();
        let mut encoded = block.encode();
        // Overwrite the 4-byte reason with invalid UTF-8 bytes.
        let len = encoded.len();
        encoded[len - 4..].copy_from_slice(&[0xFF, 0xFE, 0xFD, 0xFC]);
        prop_assert!(matches!(
            Block::decode(&key, &encoded),
            Err(StoreError::Corrupt(_))
        ));
    }

    #[test]
    fn be_u64_seq_num_and_hash_of_invariants(
        num in any::<u32>(),
        digest in any::<[u8; 32]>(),
        bad_u64_len in (0_usize..24_usize).prop_filter("not 8", |len| *len != 8),
        bad_hash_len in (0_usize..48_usize).prop_filter("not 32", |len| *len != 32),
    ) {
        let bytes = u64::from(num).to_be_bytes();
        prop_assert_eq!(be_u64(&bytes).map_err(err_case)?, u64::from(num));
        prop_assert!(matches!(
            be_u64(&vec![0_u8; bad_u64_len]),
            Err(StoreError::Corrupt(_))
        ));

        prop_assert_eq!(seq_num(u64::from(num)).map_err(err_case)?, num);

        let parsed = hash_of(&digest).map_err(err_case)?;
        prop_assert_eq!(parsed.as_bytes(), &digest);
        prop_assert!(matches!(
            hash_of(&vec![0_u8; bad_hash_len]),
            Err(StoreError::Corrupt(_))
        ));

        prop_assert!(matches!(corrupt("audit"), StoreError::Corrupt(_)));
    }

    #[test]
    fn refusal_and_ingest_reason_mappings(
        msg in "[a-z0-9 ]{0,32}",
        id_bytes in any::<[u8; 32]>(),
        author_bytes in any::<[u8; 32]>(),
        seq in any::<u32>(),
    ) {
        let id = Hash::from_bytes(id_bytes);
        prop_assert_eq!(Refusal::Malformed(msg.clone()).reason(), None);
        prop_assert_eq!(Refusal::Frozen.reason(), Some(Reason::Frozen));
        prop_assert_eq!(Refusal::WaitingFull.reason(), Some(Reason::Waiting));

        prop_assert_eq!(
            Ingest::Accepted { id, released: Vec::new() }.reason(),
            None
        );
        prop_assert_eq!(Ingest::Duplicate { id }.reason(), None);
        prop_assert_eq!(
            Ingest::Fork { author: author_bytes, seq }.reason(),
            None
        );
        prop_assert_eq!(Ingest::Waiting { id }.reason(), Some(Reason::Waiting));
        prop_assert_eq!(
            Ingest::Voided { id, released: Vec::new() }.reason(),
            Some(Reason::Voided)
        );
        prop_assert_eq!(
            Ingest::Refused(Refusal::Malformed(msg)).reason(),
            None
        );
        prop_assert_eq!(
            Ingest::Refused(Refusal::Frozen).reason(),
            Some(Reason::Frozen)
        );
        prop_assert_eq!(
            Ingest::Refused(Refusal::WaitingFull).reason(),
            Some(Reason::Waiting)
        );
    }
}
