//! Cross-module Phase 5 property-based tests spanning `event_types`, `range`,
//! `store_traits`, and `admission` (#4405).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use p2panda_core::Hash;
use proptest::prelude::*;

use id_store::admission::{
    AdmissionClaims, Annotation, HookId, LifecycleRejection, MAX_ANNOTATION_BYTES_PER_HOOK,
    MAX_ANNOTATIONS_PER_HOOK, MAX_ANNOTATIONS_TOTAL, MemoryOperationLedger, MemoryOutboxJournal,
    OperationId, OperationLedger, OutboxJournal,
};
use id_store::event_types::{
    Block, BlockKind, Chain, FILE_NAME, StoreError, be_u64, hash_of, seq_num,
};
use id_store::range::{Id as RangeId, KEY_LEN as RANGE_KEY_LEN, Key as RangeKey};

fn valid_block_kinds() -> Vec<BlockKind> {
    (0u8..=u8::MAX)
        .filter_map(BlockKind::from_tag)
        .collect()
}

fn visible_ascii_label() -> impl Strategy<Value = String> {
    proptest::collection::vec(0x21u8..=0x7eu8, 1..=32)
        .prop_map(|bytes| String::from_utf8(bytes).unwrap())
}

proptest! {
    #[test]
    fn chain_encode_decode_roundtrip_and_corrupt_rejection(
        next_seq in 0u64..1_000_000u64,
        head_bytes in any::<[u8; 32]>(),
        frozen in any::<bool>(),
        bad_flag in 2u8..=u8::MAX,
    ) {
        prop_assert_eq!(FILE_NAME, "events.redb");
        let head = if next_seq == 0 {
            None
        } else {
            Some(Hash::from_bytes(head_bytes))
        };
        let chain = Chain {
            next_seq: seq_num(next_seq).unwrap(),
            head,
            frozen,
        };
        let encoded = chain.encode();
        let decoded = Chain::decode(&encoded).unwrap();
        prop_assert_eq!(decoded, chain);

        // Corrupt frozen flag must be rejected.
        let mut bad_row = encoded;
        bad_row[40] = bad_flag;
        prop_assert!(matches!(Chain::decode(&bad_row), Err(StoreError::Corrupt(_))), "assertion failed");

        // Truncated row must be rejected.
        prop_assert!(matches!(Chain::decode(&encoded[..40]), Err(StoreError::Corrupt(_))), "assertion failed");
    }

    #[test]
    fn block_codec_and_exclusive_expiry_invariants(
        kind_idx in 0usize..16usize,
        value in proptest::collection::vec(any::<u8>(), 0..=48),
        added_at_ms in any::<u64>(),
        expiry in proptest::option::of(1u64..u64::MAX),
        reason in "[a-zA-Z0-9 _\\-]{0,64}",
    ) {
        let kinds = valid_block_kinds();
        prop_assume!(!kinds.is_empty());
        let kind = kinds[kind_idx % kinds.len()];

        let block = Block {
            kind,
            value,
            added_at_ms,
            reason,
            expires_at_ms: expiry,
        };
        let key = block.key();
        let encoded = block.encode();
        let decoded = Block::decode(&key, &encoded).unwrap();
        prop_assert_eq!(decoded, block.clone());

        match expiry {
            None => {
                prop_assert!(block.is_active(0), "assertion failed");
                prop_assert!(block.is_active(u64::MAX), "assertion failed");
            }
            Some(exp) => {
                prop_assert!(block.is_active(exp - 1), "assertion failed");
                prop_assert!(!block.is_active(exp), "assertion failed");
                prop_assert!(!block.is_active(exp.saturating_add(1)), "assertion failed");
            }
        }

        // Empty key or truncated value must fail with StoreError::Corrupt.
        prop_assert!(matches!(Block::decode(&[], &encoded), Err(StoreError::Corrupt(_))), "assertion failed");
        prop_assert!(matches!(Block::decode(&key, &encoded[..10]), Err(StoreError::Corrupt(_))), "assertion failed");
    }

    #[test]
    fn range_key_layout_matches_big_endian_helpers(
        author in any::<[u8; 32]>(),
        seq_a in 0u64..100_000u64,
        seq_b in 0u64..100_000u64,
        id_bytes in any::<RangeId>(),
    ) {
        prop_assert_eq!(RANGE_KEY_LEN, 72);

        let mut key_a: RangeKey = [0u8; RANGE_KEY_LEN];
        key_a[..32].copy_from_slice(&author);
        key_a[32..40].copy_from_slice(&seq_a.to_be_bytes());
        key_a[40..72].copy_from_slice(&id_bytes);

        let mut key_b: RangeKey = [0u8; RANGE_KEY_LEN];
        key_b[..32].copy_from_slice(&author);
        key_b[32..40].copy_from_slice(&seq_b.to_be_bytes());
        key_b[40..72].copy_from_slice(&id_bytes);

        prop_assert_eq!(be_u64(&key_a[32..40]).unwrap(), seq_a);
        prop_assert_eq!(hash_of(&key_a[40..72]).unwrap(), Hash::from_bytes(id_bytes));
        prop_assert_eq!(key_a.cmp(&key_b), seq_a.cmp(&seq_b));
    }

    #[test]
    fn admission_labels_claims_and_memory_stores_invariants(
        op_raw in visible_ascii_label(),
        hook_raw in visible_ascii_label(),
        peer_id in visible_ascii_label(),
        binding_id in visible_ascii_label(),
        topic in visible_ascii_label(),
        peer_key in proptest::option::of(any::<[u8; 32]>()),
        author_keys in proptest::collection::vec(any::<[u8; 32]>(), 0..=12),
        ann_val in proptest::collection::vec(any::<u8>(), 0..=64),
    ) {
        prop_assert!(MAX_ANNOTATIONS_PER_HOOK > 0, "assertion failed");
        prop_assert!(MAX_ANNOTATION_BYTES_PER_HOOK > 0, "assertion failed");
        prop_assert!(MAX_ANNOTATIONS_TOTAL >= MAX_ANNOTATIONS_PER_HOOK, "assertion failed");

        let op_id = OperationId::new(op_raw.clone()).unwrap();
        prop_assert_eq!(op_id.as_str(), op_raw.as_str());
        prop_assert!(matches!(OperationId::new(""), Err(LifecycleRejection::InvalidLabel { .. })), "assertion failed");

        let hook_id = HookId::new(hook_raw.clone()).unwrap();
        prop_assert_eq!(hook_id.as_str(), hook_raw.as_str());

        let ann = Annotation::new(hook_raw.clone(), op_raw.clone(), ann_val.clone()).unwrap();
        prop_assert_eq!(ann.namespace(), hook_raw.as_str());
        prop_assert_eq!(ann.key(), op_raw.as_str());
        prop_assert_eq!(ann.value(), ann_val.as_slice());

        let claims = AdmissionClaims::bridge(
            peer_id.clone(),
            binding_id.clone(),
            topic.clone(),
            peer_key,
            author_keys.clone(),
        )
        .unwrap();
        prop_assert_eq!(claims.peer_id(), peer_id.as_str());
        prop_assert_eq!(claims.binding_id(), binding_id.as_str());
        prop_assert_eq!(claims.topic(), topic.as_str());
        prop_assert_eq!(claims.peer_key(), peer_key.as_ref());

        let mut expected_keys = author_keys;
        expected_keys.sort_unstable();
        expected_keys.dedup();
        prop_assert_eq!(claims.author_keys(), expected_keys.as_slice());

        let ledger = MemoryOperationLedger::new();
        prop_assert!(ledger.entry(&op_id).is_none(), "assertion failed");

        let outbox = MemoryOutboxJournal::new();
        prop_assert!(outbox.pending().unwrap().is_empty(), "assertion failed");
    }
}
