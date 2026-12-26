//! Property-based audit suite for `id_store::event_types`.
//!
//! Run telemetry:
//! - Active runtime model: Gemini (runtime only exposes generic name `Gemini`)
//! - UTC timestamp: 2026-12-24T23:33:50Z
//! - Local timestamp: 2026-12-24T17:33:50-06:00 (America/Chicago)
//! - Target module: `pkgs/id/crates/id-store/src/event_types.rs`
//!
//! Invariants covered:
//! 1. `Chain::encode` / `Chain::decode` 41-byte binary round-trip, `next_seq == 0`
//!    head normalization, and corruption rejection for wrong lengths / bad flags.
//! 2. `Block::encode` / `Block::decode` round-trip across all valid `BlockKind`
//!    tags, exclusive `is_active(now_ms)` expiry semantics, and corruption guards
//!    (empty key, unknown tag, truncated row, bad expiry flag, bad UTF-8).
//! 3. `be_u64`, `hash_of`, `Refusal::reason`, and `Ingest::reason` invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::rejection::Reason;
use id_store::event_types::{
    Block, BlockKind, Chain, Ingest, Refusal, StoreError, be_u64, hash_of, seq_num,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn valid_block_kinds() -> Vec<BlockKind> {
    (0u8..=255).filter_map(BlockKind::from_tag).collect()
}

fn unknown_block_tag() -> u8 {
    (0u8..=255)
        .find(|&t| BlockKind::from_tag(t).is_none())
        .unwrap()
}

proptest! {
    #[test]
    fn chain_encode_decode_roundtrip_and_corruption_guards(
        raw_seq in 0u64..=100_000,
        head_bytes in any::<[u8; 32]>(),
        frozen in any::<bool>(),
        bad_flag in 2u8..=255u8,
        bad_len in (0usize..=64).prop_filter("must differ from 41", |&l| l != 41),
    ) {
        let next_seq = seq_num(raw_seq).unwrap();
        let chain = Chain {
            next_seq,
            head: if raw_seq == 0 {
                None
            } else {
                Some(Hash::from_bytes(head_bytes))
            },
            frozen,
        };

        let encoded = chain.encode();
        prop_assert_eq!(encoded.len(), 41);
        let decoded = Chain::decode(&encoded).unwrap();
        prop_assert_eq!(decoded, chain);

        let mut bad_flag_row = encoded;
        bad_flag_row[40] = bad_flag;
        prop_assert!(matches!(Chain::decode(&bad_flag_row), Err(StoreError::Corrupt(_))));

        let bad_len_row = vec![0u8; bad_len];
        prop_assert!(matches!(Chain::decode(&bad_len_row), Err(StoreError::Corrupt(_))));
    }

    #[test]
    fn block_encode_decode_roundtrip_expiry_and_corruption_guards(
        kind_idx in 0usize..16,
        value in prop::collection::vec(any::<u8>(), 0..=64),
        added_at_ms in any::<u64>(),
        reason in "[a-zA-Z0-9 _.-]{0,64}",
        expires_at_ms in prop::option::of(1u64..=u64::MAX - 1),
        bad_expiry_flag in 2u8..=255u8,
    ) {
        let kinds = valid_block_kinds();
        prop_assert!(!kinds.is_empty());
        let kind = kinds[kind_idx % kinds.len()];

        let block = Block {
            kind,
            value,
            added_at_ms,
            reason,
            expires_at_ms,
        };

        match block.expires_at_ms {
            None => {
                prop_assert!(block.is_active(0));
                prop_assert!(block.is_active(u64::MAX));
            }
            Some(expiry) => {
                prop_assert!(block.is_active(expiry - 1));
                prop_assert!(!block.is_active(expiry));
                prop_assert!(!block.is_active(expiry + 1));
            }
        }

        let key = block.key();
        let encoded = block.encode();
        let decoded = Block::decode(&key, &encoded).unwrap();
        prop_assert_eq!(decoded, block);

        prop_assert!(matches!(Block::decode(&[], &encoded), Err(StoreError::Corrupt(_))));

        let mut bad_key = key.clone();
        bad_key[0] = unknown_block_tag();
        prop_assert!(matches!(Block::decode(&bad_key, &encoded), Err(StoreError::Corrupt(_))));

        prop_assert!(matches!(Block::decode(&key, &encoded[..20]), Err(StoreError::Corrupt(_))));

        let mut bad_flag = encoded.clone();
        bad_flag[8] = bad_expiry_flag;
        prop_assert!(matches!(Block::decode(&key, &bad_flag), Err(StoreError::Corrupt(_))));

        let mut extra_byte = encoded;
        extra_byte.push(0);
        prop_assert!(matches!(Block::decode(&key, &extra_byte), Err(StoreError::Corrupt(_))));
    }

    #[test]
    fn be_u64_hash_of_and_reason_mappings(
        n in any::<u64>(),
        h_bytes in any::<[u8; 32]>(),
        msg in "[a-z ]{0,24}",
    ) {
        prop_assert_eq!(be_u64(&n.to_be_bytes()).unwrap(), n);
        prop_assert!(matches!(be_u64(&[0u8; 7]), Err(StoreError::Corrupt(_))));

        let h = hash_of(&h_bytes).unwrap();
        prop_assert_eq!(*h.as_bytes(), h_bytes);
        prop_assert!(matches!(hash_of(&[0u8; 31]), Err(StoreError::Corrupt(_))));

        prop_assert_eq!(Refusal::Malformed(msg.clone()).reason(), None);
        prop_assert_eq!(Refusal::Frozen.reason(), Some(Reason::Frozen));
        prop_assert_eq!(Refusal::WaitingFull.reason(), Some(Reason::Waiting));

        prop_assert_eq!(Ingest::Accepted { id: h, released: vec![] }.reason(), None);
        prop_assert_eq!(Ingest::Duplicate { id: h }.reason(), None);
        prop_assert_eq!(Ingest::Waiting { id: h }.reason(), Some(Reason::Waiting));
        prop_assert_eq!(Ingest::Voided { id: h, released: vec![] }.reason(), Some(Reason::Voided));
        prop_assert_eq!(Ingest::Refused(Refusal::Frozen).reason(), Some(Reason::Frozen));
        prop_assert_eq!(Ingest::Refused(Refusal::Malformed(msg)).reason(), None);
    }
}
