//! Pass 6 property-based tests for `id_store::event_types` (Refs #4405, Refs #3950).
//!
//! Validates `Chain` encode/decode round-trips and corruption rejection,
//! `Block` key/value round-trips, exclusive expiry boundary semantics, and
//! `be_u64` / `hash_of` length checks.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::event_types::{
    Block, BlockKind, Chain, Refusal, StoreError, be_u64, hash_of, seq_num,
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
    #[test]
    fn chain_encode_decode_roundtrips_and_rejects_bad_flag_or_len(
        next_seq in 0_u64..100_000,
        head_bytes in any::<[u8; 32]>(),
        frozen in any::<bool>(),
        bad_flag in 2_u8..=u8::MAX,
    ) {
        let head = (next_seq > 0).then(|| Hash::from_bytes(head_bytes));
        let chain = Chain {
            next_seq: seq_num(next_seq).unwrap(),
            head,
            frozen,
        };
        let encoded = chain.encode();
        let decoded = Chain::decode(&encoded).unwrap();
        prop_assert_eq!(decoded, chain);

        let mut corrupted = encoded;
        corrupted[40] = bad_flag;
        prop_assert!(matches!(Chain::decode(&corrupted), Err(StoreError::Corrupt(_))));

        prop_assert!(matches!(Chain::decode(&encoded[..40]), Err(StoreError::Corrupt(_))));
    }

    #[test]
    fn block_encode_decode_roundtrips_and_expiry_is_exclusive(
        kind in arb_block_kind(),
        value in prop::collection::vec(any::<u8>(), 0..64),
        added_at_ms in any::<u64>(),
        reason in ".{0,128}",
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
        let decoded = Block::decode(&key, &encoded).unwrap();
        prop_assert_eq!(&decoded, &block);

        let expected_active = expires_at_ms.map_or(true, |expiry| expiry > now_ms);
        prop_assert_eq!(block.is_active(now_ms), expected_active);

        if let Some(expiry) = expires_at_ms {
            prop_assert!(!block.is_active(expiry));
            if expiry > 0 {
                prop_assert!(block.is_active(expiry - 1));
            }
        }

        // Empty key or truncated value must fail cleanly as Corrupt.
        prop_assert!(matches!(Block::decode(&[], &encoded), Err(StoreError::Corrupt(_))));
        prop_assert!(matches!(Block::decode(&key, &encoded[..20]), Err(StoreError::Corrupt(_))));
    }

    #[test]
    fn be_u64_and_hash_of_roundtrip_and_reject_wrong_lengths(
        n in any::<u64>(),
        bytes in any::<[u8; 32]>(),
    ) {
        let nb = n.to_be_bytes();
        prop_assert_eq!(be_u64(&nb).unwrap(), n);
        prop_assert!(matches!(be_u64(&nb[..7]), Err(StoreError::Corrupt(_))));

        prop_assert_eq!(*hash_of(&bytes).unwrap().as_bytes(), bytes);
        prop_assert!(matches!(hash_of(&bytes[..31]), Err(StoreError::Corrupt(_))));

        prop_assert!(Refusal::Malformed("bad".to_owned()).reason().is_none());
        prop_assert!(Refusal::Frozen.reason().is_some());
        prop_assert!(Refusal::WaitingFull.reason().is_some());
    }
}
