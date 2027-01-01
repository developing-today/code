//! Additive property-based audit tests for `id_store::event_types`.
//!
//! Validates pure, deterministic vocabulary and wire/row encoding invariants:
//! - `Chain::encode` / `Chain::decode` round-trips and corruption rejection
//! - `Block::is_active` exclusive-expiry boundary, `Block::key`, and `Block::encode`/`decode`
//! - `be_u64`, `seq_num`, and `hash_of` parsing and length-check invariants
//! - `Refusal::reason`, `Ingest::reason`, `corrupt`, and `StoreError` display invariants

use id_core::rejection::Reason;
use id_store::event_types::{
    Block, BlockKind, Chain, FILE_NAME, Ingest, Refusal, StoreError, be_u64, corrupt, hash_of,
    seq_num,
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

fn arb_hash_bytes() -> impl Strategy<Value = [u8; 32]> {
    proptest::array::uniform32(any::<u8>())
}

proptest! {
    #[test]
    fn chain_encode_decode_roundtrip_for_valid_chains(
        raw_seq in 1u64..=10_000_000u64,
        head_bytes in arb_hash_bytes(),
        frozen in any::<bool>(),
    ) {
        let Ok(zero_seq) = seq_num(0) else {
            prop_assert!(false, "zero sequence number must be valid");
            return Ok(());
        };
        let zero_chain = Chain {
            next_seq: zero_seq,
            head: None,
            frozen,
        };
        let encoded_zero = zero_chain.encode();
        prop_assert_eq!(encoded_zero.len(), 41);
        let Ok(decoded_zero) = Chain::decode(&encoded_zero) else {
            prop_assert!(false, "valid zero Chain must decode");
            return Ok(());
        };
        prop_assert_eq!(decoded_zero, zero_chain);

        let Ok(next_seq) = seq_num(raw_seq) else {
            prop_assert!(false, "small positive sequence number must be valid");
            return Ok(());
        };
        let non_zero_chain = Chain {
            next_seq,
            head: Some(Hash::from_bytes(head_bytes)),
            frozen,
        };
        let encoded = non_zero_chain.encode();
        prop_assert_eq!(encoded.len(), 41);
        let Ok(decoded) = Chain::decode(&encoded) else {
            prop_assert!(false, "valid non-zero Chain must decode");
            return Ok(());
        };
        prop_assert_eq!(decoded, non_zero_chain);
    }

    #[test]
    fn chain_decode_rejects_wrong_length_and_invalid_frozen_flag(
        bytes in proptest::collection::vec(any::<u8>(), 0..=80).prop_filter("len != 41", |b| b.len() != 41),
        bad_frozen in 2u8..=255u8,
        head_bytes in arb_hash_bytes(),
    ) {
        prop_assert!(matches!(Chain::decode(&bytes), Err(StoreError::Corrupt(_))));

        let mut row = [0u8; 41];
        if let Some(seq_slot) = row.get_mut(..8) {
            seq_slot.copy_from_slice(&1u64.to_be_bytes());
        }
        if let Some(head_slot) = row.get_mut(8..40) {
            head_slot.copy_from_slice(&head_bytes);
        }
        if let Some(flag) = row.get_mut(40) {
            *flag = bad_frozen;
        }
        prop_assert!(matches!(Chain::decode(&row), Err(StoreError::Corrupt(_))));

        let default_chain = Chain::default();
        prop_assert_eq!(u64::from(default_chain.next_seq), 0);
        prop_assert_eq!(default_chain.head, None);
        prop_assert!(!default_chain.frozen);
        let Ok(decoded_default) = Chain::decode(&default_chain.encode()) else {
            prop_assert!(false, "Chain::default() must round-trip");
            return Ok(());
        };
        prop_assert_eq!(decoded_default, default_chain);
    }

    #[test]
    fn block_encode_decode_roundtrip_and_key_prefix(
        kind in arb_block_kind(),
        value in proptest::collection::vec(any::<u8>(), 0..=64),
        added_at_ms in any::<u64>(),
        reason in any::<String>(),
        expires_at_ms in proptest::option::of(any::<u64>()),
    ) {
        let block = Block {
            kind,
            value: value.clone(),
            added_at_ms,
            reason: reason.clone(),
            expires_at_ms,
        };
        let key = block.key();
        prop_assert_eq!(key.len(), 1 + value.len());
        prop_assert_eq!(key.first().copied(), Some(kind.tag()));
        prop_assert_eq!(key.get(1..), Some(value.as_slice()));

        let encoded = block.encode();
        prop_assert_eq!(encoded.len(), 21 + reason.len());
        let Ok(decoded) = Block::decode(&key, &encoded) else {
            prop_assert!(false, "valid Block must decode");
            return Ok(());
        };
        prop_assert_eq!(decoded, block);
    }

    #[test]
    fn block_is_active_exclusive_expiry_boundary(
        kind in arb_block_kind(),
        added_at_ms in any::<u64>(),
        now_ms in any::<u64>(),
        expiry in any::<u64>(),
    ) {
        let permanent = Block {
            kind,
            value: Vec::new(),
            added_at_ms,
            reason: String::new(),
            expires_at_ms: None,
        };
        prop_assert!(permanent.is_active(now_ms));
        prop_assert!(permanent.is_active(0));
        prop_assert!(permanent.is_active(u64::MAX));

        let timed = Block {
            kind,
            value: Vec::new(),
            added_at_ms,
            reason: String::new(),
            expires_at_ms: Some(expiry),
        };
        prop_assert_eq!(timed.is_active(now_ms), expiry > now_ms);
        prop_assert!(!timed.is_active(expiry));
        if expiry > 0 {
            prop_assert!(timed.is_active(expiry - 1));
        }
    }

    #[test]
    fn block_decode_rejects_corrupt_inputs(
        kind in arb_block_kind(),
        unknown_tag in 3u8..=255u8,
        short_val in proptest::collection::vec(any::<u8>(), 0..21),
        bad_expiry_flag in 2u8..=255u8,
        extra_bytes in proptest::collection::vec(any::<u8>(), 1..=16),
    ) {
        let valid = Block {
            kind,
            value: vec![1, 2, 3],
            added_at_ms: 42,
            reason: "spam".to_owned(),
            expires_at_ms: Some(100),
        };
        let valid_key = valid.key();
        let valid_val = valid.encode();

        // Empty key
        prop_assert!(matches!(Block::decode(&[], &valid_val), Err(StoreError::Corrupt(_))));

        // Unknown kind tag
        let bad_tag_key = vec![unknown_tag, 1, 2, 3];
        prop_assert!(matches!(Block::decode(&bad_tag_key, &valid_val), Err(StoreError::Corrupt(_))));

        // Value too short (< 21 bytes)
        prop_assert!(matches!(Block::decode(&valid_key, &short_val), Err(StoreError::Corrupt(_))));

        // Bad expiry flag (not 0 or 1)
        let mut bad_flag_val = valid_val.clone();
        if let Some(flag) = bad_flag_val.get_mut(8) {
            *flag = bad_expiry_flag;
        }
        prop_assert!(matches!(Block::decode(&valid_key, &bad_flag_val), Err(StoreError::Corrupt(_))));

        // Trailing bytes causing reason_len mismatch
        let mut extra_val = valid_val;
        extra_val.extend_from_slice(&extra_bytes);
        prop_assert!(matches!(Block::decode(&valid_key, &extra_val), Err(StoreError::Corrupt(_))));

        // Invalid UTF-8 in reason with matching length header
        let mut bad_utf8 = Vec::with_capacity(23);
        bad_utf8.extend_from_slice(&0u64.to_be_bytes());
        bad_utf8.push(0);
        bad_utf8.extend_from_slice(&0u64.to_be_bytes());
        bad_utf8.extend_from_slice(&2u32.to_be_bytes());
        bad_utf8.extend_from_slice(&[0xFF, 0xFE]);
        prop_assert!(matches!(Block::decode(&valid_key, &bad_utf8), Err(StoreError::Corrupt(_))));
    }

    #[test]
    fn be_u64_seq_num_and_hash_of_invariants(
        n in any::<u64>(),
        small_seq in 0u64..=10_000_000u64,
        bad_u64 in proptest::collection::vec(any::<u8>(), 0..=24).prop_filter("len != 8", |b| b.len() != 8),
        hash_bytes in arb_hash_bytes(),
        bad_hash in proptest::collection::vec(any::<u8>(), 0..=48).prop_filter("len != 32", |b| b.len() != 32),
    ) {
        let Ok(parsed_u64) = be_u64(&n.to_be_bytes()) else {
            prop_assert!(false, "8-byte slice must decode via be_u64");
            return Ok(());
        };
        prop_assert_eq!(parsed_u64, n);
        prop_assert!(matches!(be_u64(&bad_u64), Err(StoreError::Corrupt(_))));

        let Ok(parsed_seq) = seq_num(small_seq) else {
            prop_assert!(false, "small u64 must convert to SeqNum");
            return Ok(());
        };
        prop_assert_eq!(u64::from(parsed_seq), small_seq);

        let Ok(parsed_hash) = hash_of(&hash_bytes) else {
            prop_assert!(false, "32-byte slice must decode via hash_of");
            return Ok(());
        };
        prop_assert_eq!(parsed_hash.as_bytes(), &hash_bytes);
        prop_assert!(matches!(hash_of(&bad_hash), Err(StoreError::Corrupt(_))));
    }

    #[test]
    fn refusal_and_ingest_reason_mapping_invariants(
        msg in any::<String>(),
        id_bytes in arb_hash_bytes(),
        author in arb_hash_bytes(),
        raw_seq in 0u64..=10_000u64,
    ) {
        let id = Hash::from_bytes(id_bytes);
        let Ok(seq) = seq_num(raw_seq) else {
            prop_assert!(false, "small seq must be valid");
            return Ok(());
        };

        let malformed = Refusal::Malformed(msg);
        prop_assert_eq!(malformed.reason(), None);
        prop_assert_eq!(Refusal::Frozen.reason(), Some(Reason::Frozen));
        prop_assert_eq!(Refusal::WaitingFull.reason(), Some(Reason::Waiting));

        prop_assert_eq!(Ingest::Accepted { id, released: Vec::new() }.reason(), None);
        prop_assert_eq!(Ingest::Duplicate { id }.reason(), None);
        prop_assert_eq!(Ingest::Fork { author, seq }.reason(), None);
        prop_assert_eq!(Ingest::Waiting { id }.reason(), Some(Reason::Waiting));
        prop_assert_eq!(Ingest::Voided { id, released: Vec::new() }.reason(), Some(Reason::Voided));
        prop_assert_eq!(Ingest::Refused(malformed.clone()).reason(), malformed.reason());
        prop_assert_eq!(Ingest::Refused(Refusal::Frozen).reason(), Some(Reason::Frozen));
        prop_assert_eq!(Ingest::Refused(Refusal::WaitingFull).reason(), Some(Reason::Waiting));
    }

    #[test]
    fn store_error_display_and_corrupt_helper_invariants(
        msg in "[a-zA-Z0-9 ._-]{1,32}",
        id_bytes in arb_hash_bytes(),
        raw_seq in 0u64..=10_000u64,
    ) {
        let err = corrupt(msg.clone());
        prop_assert!(matches!(err, StoreError::Corrupt(ref s) if s == &msg));
        prop_assert!(err.to_string().contains(&msg));

        let in_use = StoreError::InUse.to_string();
        prop_assert!(in_use.contains(FILE_NAME));

        let not_a_store = StoreError::NotAStore(msg.clone()).to_string();
        prop_assert!(not_a_store.contains(FILE_NAME));
        prop_assert!(not_a_store.contains(&msg));

        let Ok(seq) = seq_num(raw_seq) else {
            prop_assert!(false, "small seq must be valid");
            return Ok(());
        };
        // Hoisted out of prop_assert!: struct-variant braces in the
        // stringified condition are parsed as a format string.
        // Variants: event_types.rs:63 (Occupied), :70 (MissingBody).
        let occupied = StoreError::Occupied { seq }.to_string();
        let missing = StoreError::MissingBody { id: Hash::from_bytes(id_bytes) }.to_string();
        prop_assert!(!occupied.is_empty());
        prop_assert!(!missing.is_empty());
        prop_assert!(!StoreError::Unusable.to_string().is_empty());
        prop_assert!(!StoreError::NotMember.to_string().is_empty());
    }
}
