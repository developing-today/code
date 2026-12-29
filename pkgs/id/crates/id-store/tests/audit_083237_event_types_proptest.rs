#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_store::event_types` (run 083237, Refs #4405, #20785).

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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn chain_encode_decode_roundtrip_and_corruption_checks(
        raw_seq in 0u64..=1_000_000,
        head_bytes in any::<[u8; 32]>(),
        frozen in any::<bool>(),
        bad_frozen in 2u8..=255,
    ) {
        let next_seq = seq_num(raw_seq).unwrap();
        let chain = Chain {
            next_seq,
            head: if raw_seq == 0 { None } else { Some(Hash::from_bytes(head_bytes)) },
            frozen,
        };
        let encoded = chain.encode();
        let decoded = Chain::decode(&encoded).unwrap();
        prop_assert_eq!(decoded, chain);

        // Truncated row rejects as Corrupt
        prop_assert!(matches!(Chain::decode(&encoded[..40]), Err(StoreError::Corrupt(_))));

        // Invalid frozen flag byte rejects as Corrupt
        let mut bad = encoded;
        bad[40] = bad_frozen;
        prop_assert!(matches!(Chain::decode(&bad), Err(StoreError::Corrupt(_))));
    }

    #[test]
    fn block_encode_decode_roundtrip_and_expiry_exclusivity(
        kind in arb_block_kind(),
        value in prop::collection::vec(any::<u8>(), 0..=48),
        added_at_ms in any::<u64>(),
        reason in "[A-Za-z0-9 ._-]{0,64}",
        expires_at_ms in prop::option::of(1u64..=(u64::MAX - 1)),
        bad_tag in 3u8..=255,
        bad_flag in 2u8..=255,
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

        match expires_at_ms {
            None => {
                prop_assert!(block.is_active(0));
                prop_assert!(block.is_active(u64::MAX));
            }
            Some(exp) => {
                prop_assert!(block.is_active(exp - 1));
                prop_assert!(!block.is_active(exp));
                prop_assert!(!block.is_active(exp + 1));
            }
        }

        // Empty key or unknown kind tag rejects as Corrupt
        prop_assert!(matches!(Block::decode(&[], &encoded), Err(StoreError::Corrupt(_))));
        let mut bad_key = key.clone();
        bad_key[0] = bad_tag;
        prop_assert!(matches!(Block::decode(&bad_key, &encoded), Err(StoreError::Corrupt(_))));

        // Bad expiry flag rejects as Corrupt
        let mut bad_val = encoded.clone();
        bad_val[8] = bad_flag;
        prop_assert!(matches!(Block::decode(&key, &bad_val), Err(StoreError::Corrupt(_))));

        // Truncated value rejects as Corrupt
        prop_assert!(matches!(Block::decode(&key, &encoded[..20]), Err(StoreError::Corrupt(_))));
    }

    #[test]
    fn primitives_and_ingest_reason_invariants(
        n in any::<u64>(),
        hash_bytes in any::<[u8; 32]>(),
        msg in "[a-z ]{1,24}",
    ) {
        let n_bytes = n.to_be_bytes();
        prop_assert_eq!(be_u64(&n_bytes).unwrap(), n);
        prop_assert!(matches!(be_u64(&n_bytes[..7]), Err(StoreError::Corrupt(_))));

        let h = hash_of(&hash_bytes).unwrap();
        prop_assert_eq!(h.as_bytes(), &hash_bytes);
        prop_assert!(matches!(hash_of(&hash_bytes[..31]), Err(StoreError::Corrupt(_))));

        prop_assert_eq!(Refusal::Malformed(msg.clone()).reason(), None);
        prop_assert_eq!(Refusal::Frozen.reason(), Some(Reason::Frozen));
        prop_assert_eq!(Refusal::WaitingFull.reason(), Some(Reason::Waiting));

        prop_assert_eq!(Ingest::Accepted { id: h, released: Vec::new() }.reason(), None);
        prop_assert_eq!(Ingest::Duplicate { id: h }.reason(), None);
        prop_assert_eq!(Ingest::Waiting { id: h }.reason(), Some(Reason::Waiting));
        prop_assert_eq!(Ingest::Voided { id: h, released: Vec::new() }.reason(), Some(Reason::Voided));
        prop_assert_eq!(Ingest::Refused(Refusal::Frozen).reason(), Some(Reason::Frozen));
        prop_assert_eq!(Ingest::Refused(Refusal::Malformed(msg)).reason(), None);
    }
}
