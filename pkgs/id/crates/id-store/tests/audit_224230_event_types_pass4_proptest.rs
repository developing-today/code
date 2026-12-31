//! Pass-4 property-based audit tests for `id_store::event_types` (Refs #4405).
//!
//! Validates:
//! - `Chain::encode` / `Chain::decode` 41-byte fixed-layout round-trips,
//!   `next_seq == 0` head normalization, and `StoreError::Corrupt` on wrong
//!   lengths or unknown frozen flags (`>= 2`).
//! - `Block::key` / `Block::encode` / `Block::decode` round-trips across all
//!   `BlockKind` variants, exclusive expiry (`expiry > now_ms`), and
//!   `StoreError::Corrupt` on empty keys, unknown kind tags, truncated payloads,
//!   invalid expiry flags, mismatched reason lengths, and invalid UTF-8.
//! - `be_u64`, `hash_of`, and `seq_num` exact byte-length guards.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::event_types::{Block, BlockKind, Chain, StoreError, be_u64, hash_of, seq_num};
use p2panda_core::Hash;
use p2panda_core::SeqNum;
use proptest::prelude::*;

fn block_kind_strategy() -> BoxedStrategy<BlockKind> {
    prop_oneof![
        Just(BlockKind::PeerKey),
        Just(BlockKind::Ip),
        Just(BlockKind::TopicTag),
    ]
    .boxed()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `Chain::encode` and `Chain::decode` must round-trip all valid chain
    /// states and fail with `StoreError::Corrupt` on length or flag corruption.
    #[test]
    fn prop_chain_row_encode_decode_and_corruption_guards(
        // Chain::next_seq is a p2panda SeqNum (fits u32) since the event_types
        // rework; generate in range so seq_num() accepts every case.
        next_seq in 0u64..=u64::from(u32::MAX),
        head_bytes in any::<[u8; 32]>(),
        frozen in any::<bool>(),
        bad_flag in 2u8..=u8::MAX,
    ) {
        let head = if next_seq == 0 {
            None
        } else {
            Some(Hash::from_bytes(head_bytes))
        };
        let chain = Chain {
            next_seq: SeqNum::try_from(next_seq).unwrap(),
            head,
            frozen,
        };
        let encoded = chain.encode();
        assert_eq!(encoded.len(), 41);
        let decoded = Chain::decode(&encoded).unwrap();
        assert_eq!(decoded, chain);

        // Wrong lengths -> Corrupt.
        assert!(matches!(Chain::decode(&encoded[..40]), Err(StoreError::Corrupt(_))));
        let mut over = encoded.to_vec();
        over.push(0);
        assert!(matches!(Chain::decode(&over), Err(StoreError::Corrupt(_))));

        // Invalid frozen flag -> Corrupt.
        let mut bad = encoded;
        bad[40] = bad_flag;
        assert!(matches!(Chain::decode(&bad), Err(StoreError::Corrupt(_))));
    }

    /// `Block` key/value encoding must round-trip cleanly, enforce exclusive
    /// expiry (`expiry > now_ms`), and reject corrupted keys, flags, lengths,
    /// and non-UTF-8 reasons with `StoreError::Corrupt`.
    #[test]
    fn prop_block_row_encode_decode_exclusive_expiry_and_utf8_guards(
        kind in block_kind_strategy(),
        value in prop::collection::vec(any::<u8>(), 0..=64),
        added_at_ms in any::<u64>(),
        expires_at_ms in prop::option::of(1u64..=u64::MAX),
        reason in "[A-Za-z0-9 _.:-]{0,64}",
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
        let decoded = Block::decode(&key, &encoded).unwrap();
        assert_eq!(decoded, block);

        // Exclusive expiry semantics.
        assert_eq!(
            block.is_active(now_ms),
            expires_at_ms.is_none_or(|exp| exp > now_ms)
        );
        if let Some(exp) = expires_at_ms {
            assert!(!block.is_active(exp));
            assert!(block.is_active(exp - 1));
        }

        // Empty key, unknown kind tag, truncated value, bad expiry flag, extra byte, invalid UTF-8.
        assert!(matches!(Block::decode(&[], &encoded), Err(StoreError::Corrupt(_))));
        let mut bad_tag_key = key.clone();
        bad_tag_key[0] = 0xFF;
        assert!(matches!(
            Block::decode(&bad_tag_key, &encoded),
            Err(StoreError::Corrupt(_))
        ));
        assert!(matches!(
            Block::decode(&key, &encoded[..20]),
            Err(StoreError::Corrupt(_))
        ));
        let mut bad_exp = encoded.clone();
        bad_exp[8] = bad_flag;
        assert!(matches!(
            Block::decode(&key, &bad_exp),
            Err(StoreError::Corrupt(_))
        ));
        let mut trailing = encoded.clone();
        trailing.push(0x41);
        assert!(matches!(
            Block::decode(&key, &trailing),
            Err(StoreError::Corrupt(_))
        ));

        // Invalid UTF-8 in reason payload.
        let mut bad_utf8 = encoded[..17].to_vec();
        bad_utf8.extend_from_slice(&2u32.to_be_bytes());
        bad_utf8.extend_from_slice(&[0xFF, 0xFE]);
        assert!(matches!(
            Block::decode(&key, &bad_utf8),
            Err(StoreError::Corrupt(_))
        ));
    }

    /// `be_u64`, `hash_of`, and `seq_num` must accept exact widths and reject
    /// all mismatched byte slices with `StoreError::Corrupt`.
    #[test]
    fn prop_be_u64_hash_of_and_seq_num_boundary_guards(
        n in any::<u64>(),
        raw_hash in any::<[u8; 32]>(),
    ) {
        let b8 = n.to_be_bytes();
        assert_eq!(be_u64(&b8).unwrap(), n);
        // seq_num returns a SeqNum newtype now; compare through u64::from
        // (the in-range half is covered by the Chain round-trip above;
        // out-of-range inputs are rejected, which is also asserted).
        if let Ok(seq) = seq_num(n) {
            assert_eq!(u64::from(seq), n);
        } else {
            assert!(n > u64::from(u32::MAX));
        }
        assert!(matches!(be_u64(&b8[..7]), Err(StoreError::Corrupt(_))));

        assert_eq!(hash_of(&raw_hash).unwrap(), Hash::from_bytes(raw_hash));
        assert!(matches!(hash_of(&raw_hash[..31]), Err(StoreError::Corrupt(_))));
    }
}
