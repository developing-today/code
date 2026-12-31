#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based audit tests for `id_store::event_types`.
//!
//! Covers:
//! - `Chain::encode` / `Chain::decode` round-trips for zero and non-zero sequences, plus
//!   fail-closed length and frozen-flag validation.
//! - `Block::key`, `Block::encode` / `Block::decode`, and exclusive `Block::is_active`
//!   expiry semantics across every valid `BlockKind` tag.
//! - `be_u64`, `seq_num`, and `hash_of` round-trips and length validation.
//! - `Refusal::reason` and `Ingest::reason` classification invariants.
//! - Fail-closed decoding on arbitrary corrupted byte slices (never panics).

use id_core::rejection::Reason;
use id_store::event_types::{
    Block, BlockKind, Chain, Ingest, Refusal, StoreError, be_u64, hash_of, seq_num,
};
use p2panda_core::{Hash, SeqNum};
use proptest::prelude::*;

fn valid_block_kinds() -> Vec<BlockKind> {
    (0_u8..=u8::MAX).filter_map(BlockKind::from_tag).collect()
}

fn arb_block_kind() -> impl Strategy<Value = BlockKind> {
    let kinds = valid_block_kinds();
    (0..kinds.len()).prop_map(move |i| kinds[i])
}

fn arb_hash() -> impl Strategy<Value = Hash> {
    any::<[u8; 32]>().prop_map(Hash::from_bytes)
}

fn arb_reason() -> impl Strategy<Value = String> {
    prop::string::string_regex("[A-Za-z0-9 _.:-]{0,64}").expect("valid regex")
}

proptest! {
    #[test]
    fn chain_encode_decode_round_trips_and_rejects_bad_length_or_flag(
        next_seq in any::<u32>(),
        head_hash in arb_hash(),
        frozen in any::<bool>(),
        bad_flag in 2_u8..=u8::MAX,
    ) {
        let chain = Chain {
            next_seq: SeqNum::from(next_seq),
            head: if next_seq == 0 { None } else { Some(head_hash) },
            frozen,
        };
        let encoded = chain.encode();
        prop_assert_eq!(encoded.len(), 41);
        let decoded = Chain::decode(&encoded).expect("valid chain row must decode");
        prop_assert_eq!(decoded, chain);

        // Invalid frozen flag (>= 2) must fail closed as Corrupt.
        let mut bad = encoded;
        bad[40] = bad_flag;
        prop_assert!(matches!(Chain::decode(&bad), Err(StoreError::Corrupt(_))));

        // Truncated or extended slices must fail closed as Corrupt.
        prop_assert!(matches!(Chain::decode(&encoded[..40]), Err(StoreError::Corrupt(_))));
        let mut extended = encoded.to_vec();
        extended.push(0);
        prop_assert!(matches!(Chain::decode(&extended), Err(StoreError::Corrupt(_))));
    }

    #[test]
    fn block_encode_decode_and_exclusive_expiry_semantics(
        kind in arb_block_kind(),
        value in prop::collection::vec(any::<u8>(), 0..64),
        added_at_ms in any::<u64>(),
        reason in arb_reason(),
        expires_at_ms in prop::option::of(any::<u64>()),
        now_ms in any::<u64>(),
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
        let decoded = Block::decode(&key, &encoded).expect("valid block must decode");
        prop_assert_eq!(decoded, block.clone());

        // Expiry is exclusive: permanent blocks are always active; expiring blocks iff expiry > now_ms.
        let expected_active = expires_at_ms.map_or(true, |expiry| expiry > now_ms);
        prop_assert_eq!(block.is_active(now_ms), expected_active);
        if let Some(expiry) = expires_at_ms {
            prop_assert!(!block.is_active(expiry));
            if expiry > 0 {
                prop_assert!(block.is_active(expiry - 1));
            }
        }
    }

    #[test]
    fn primitive_helpers_round_trip_and_reject_wrong_lengths(
        n in any::<u64>(),
        raw_hash in any::<[u8; 32]>(),
        bad_bytes in prop::collection::vec(any::<u8>(), 0..48),
    ) {
        prop_assert_eq!(be_u64(&n.to_be_bytes()).unwrap(), n);
        prop_assert_eq!(seq_num(u64::from(n as u32)).unwrap(), SeqNum::from(n as u32));
        if n > u64::from(u32::MAX) {
            prop_assert!(matches!(seq_num(n), Err(StoreError::Corrupt(_))));
        }
        prop_assert_eq!(hash_of(&raw_hash).unwrap(), Hash::from_bytes(raw_hash));

        if bad_bytes.len() != 8 {
            prop_assert!(matches!(be_u64(&bad_bytes), Err(StoreError::Corrupt(_))));
        }
        if bad_bytes.len() != 32 {
            prop_assert!(matches!(hash_of(&bad_bytes), Err(StoreError::Corrupt(_))));
        }
    }

    #[test]
    fn refusal_and_ingest_reason_classification_matches_contract(
        id in arb_hash(),
        author in any::<[u8; 32]>(),
        seq in 0u64..=10_000,
        msg in arb_reason(),
    ) {
        let seq = seq_num(seq).expect("valid seq");
        prop_assert_eq!(Refusal::Malformed(msg.clone()).reason(), None);
        prop_assert_eq!(Refusal::Frozen.reason(), Some(Reason::Frozen));
        prop_assert_eq!(Refusal::WaitingFull.reason(), Some(Reason::Waiting));

        prop_assert_eq!(Ingest::Accepted { id, released: Vec::new() }.reason(), None);
        prop_assert_eq!(Ingest::Duplicate { id }.reason(), None);
        prop_assert_eq!(Ingest::Fork { author, seq }.reason(), None);
        prop_assert_eq!(Ingest::Waiting { id }.reason(), Some(Reason::Waiting));
        prop_assert_eq!(Ingest::Voided { id, released: Vec::new() }.reason(), Some(Reason::Voided));
        prop_assert_eq!(Ingest::Refused(Refusal::Frozen).reason(), Some(Reason::Frozen));
        prop_assert_eq!(Ingest::Refused(Refusal::WaitingFull).reason(), Some(Reason::Waiting));
        prop_assert_eq!(Ingest::Refused(Refusal::Malformed(msg)).reason(), None);
    }

    #[test]
    fn decoders_never_panic_on_arbitrary_bytes(
        key in prop::collection::vec(any::<u8>(), 0..64),
        val in prop::collection::vec(any::<u8>(), 0..96),
    ) {
        let _ = Chain::decode(&val);
        let _ = Block::decode(&key, &val);
    }
}
