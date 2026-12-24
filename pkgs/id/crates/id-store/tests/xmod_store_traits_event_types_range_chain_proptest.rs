//! Cross-module property-based integration tests covering `store_traits`,
//! `event_types`, `range`, and `chain`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use p2panda_core::{Hash, SigningKey};
use proptest::prelude::*;

use id_store::chain::{ChainError, ChainExt, DOMAIN_TAG, MAX_AFTER, MAX_KIND_BYTES, decode, sign};
use id_store::event_types::{Block, BlockKind, Chain, be_u64, hash_of, seq_num};
use id_store::range::{Id, KEY_LEN, Key};

fn make_hash(tag: u8, n: u64) -> Hash {
    let mut buf = [0u8; 32];
    buf[0] = tag;
    buf[1..9].copy_from_slice(&n.to_le_bytes());
    Hash::from_bytes(buf)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn event_types_chain_and_block_codec_roundtrip_and_expiry_invariants(
        next_seq_raw in 0u64..1_000_000,
        head_tag in 1u8..250u8,
        frozen in any::<bool>(),
        kind_idx in 0usize..3,
        blocked_val in prop::collection::vec(any::<u8>(), 1..40),
        added_at in 1_000u64..1_000_000,
        ttl in 1u64..100_000,
        reason in "[a-zA-Z0-9 _.-]{0,64}",
    ) {
        // Range constants stay pinned.
        prop_assert_eq!(KEY_LEN, 72);
        let _key_check: Key = [0u8; KEY_LEN];
        let _id_check: Id = [0u8; 32];

        // Chain encode/decode round-trip.
        let ns = seq_num(next_seq_raw).unwrap();
        let head = if next_seq_raw == 0 {
            None
        } else {
            Some(make_hash(head_tag, next_seq_raw))
        };
        let chain = Chain {
            next_seq: ns,
            head,
            frozen,
        };
        let encoded = chain.encode();
        prop_assert_eq!(Chain::decode(&encoded).unwrap(), chain);

        // Wrong length and invalid frozen flag must be rejected.
        prop_assert!(Chain::decode(&encoded[..encoded.len() - 1]).is_err(), "assertion failed");
        let mut bad_flag = encoded;
        bad_flag[40] = 2;
        prop_assert!(Chain::decode(&bad_flag).is_err(), "assertion failed");

        // Helper functions round-trip cleanly.
        let be = next_seq_raw.to_be_bytes();
        prop_assert_eq!(be_u64(&be).unwrap(), next_seq_raw);
        prop_assert!(be_u64(&be[..7]).is_err(), "assertion failed");
        let raw_hash = [head_tag; 32];
        prop_assert_eq!(hash_of(&raw_hash).unwrap(), Hash::from_bytes(raw_hash));
        prop_assert!(hash_of(&raw_hash[..31]).is_err(), "assertion failed");

        // Block encode/decode round-trip and exclusive expiry semantics.
        let kind = match kind_idx {
            0 => BlockKind::PeerKey,
            1 => BlockKind::Ip,
            _ => BlockKind::TopicTag,
        };
        let expiry = added_at + ttl;
        let block = Block {
            kind,
            value: blocked_val,
            added_at_ms: added_at,
            reason,
            expires_at_ms: Some(expiry),
        };
        let b_key = block.key();
        let b_val = block.encode();
        prop_assert_eq!(Block::decode(&b_key, &b_val).unwrap(), block);

        // Active strictly before expiry, inactive at or after expiry.
        prop_assert!(block.is_active(expiry - 1), "assertion failed");
        prop_assert!(!block.is_active(expiry), "assertion failed");
        prop_assert!(!block.is_active(expiry + 1), "assertion failed");

        // Permanent block (expires_at_ms = None) is always active.
        let perm = Block {
            expires_at_ms: None,
            ..block
        };
        prop_assert!(perm.is_active(u64::MAX), "assertion failed");
        prop_assert!(Block::decode(&[], &b_val).is_err(), "assertion failed");
        prop_assert!(Block::decode(&b_key, &b_val[..4]).is_err(), "assertion failed");
    }

    #[test]
    fn chain_ext_validation_and_signed_event_canonical_decode_roundtrip(
        key_seed in prop::array::uniform32(any::<u8>()),
        kind in "[a-z][a-z0-9._-]{1,20}",
        after_count in 0usize..=4,
    ) {
        prop_assert_eq!(DOMAIN_TAG, "id.events.v1");

        let priv_key = SigningKey::from_bytes(&key_seed);
        let after: Vec<Hash> = (0..after_count).map(|i| make_hash(7, i as u64)).collect();

        let ext = ChainExt {
            kind: kind.clone(),
            after,
            group: None,
            tag: None,
            document: None,
            removes: None,
            note: None,
            link: None,
            checkpoint: None,
            rotation: None,
            chat: None,
            anchor: None,
            thread: None,
        };
        prop_assert!(ext.validate().is_ok(), "assertion failed");

        // Sign seq 0 (no backlink) -> decode round-trip preserves event ID and header.
        let ev0 = sign(&priv_key, 0, None, None, ext.clone()).unwrap();
        let decoded0 = decode(&ev0.bytes).unwrap();
        prop_assert_eq!(decoded0.id, ev0.id);
        prop_assert_eq!(decoded0.bytes, ev0.bytes);

        // Seq 0 with unexpected backlink or seq 1 without backlink must fail.
        prop_assert!(matches!(
            sign(&priv_key, 0, Some(ev0.id), None, ext.clone()),
            Err(ChainError::UnexpectedBacklink)
        ), "assertion failed");
        prop_assert!(matches!(
            sign(&priv_key, 1, None, None, ext.clone()),
            Err(ChainError::MissingBacklink(1))
        ), "assertion failed");

        // Seq 1 with backlink to ev0 round-trips cleanly.
        let ev1 = sign(&priv_key, 1, Some(ev0.id), None, ext.clone()).unwrap();
        let decoded1 = decode(&ev1.bytes).unwrap();
        prop_assert_eq!(decoded1.id, ev1.id);

        // Tampering with encoded event bytes causes decode failure.
        let mut tampered = ev1.bytes.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0x01;
        prop_assert!(decode(&tampered).is_err(), "assertion failed");

        // Oversized kind or too many `after` hashes fail ChainExt::validate.
        let mut bad_kind = ext.clone();
        bad_kind.kind = "k".repeat(MAX_KIND_BYTES + 1);
        prop_assert!(bad_kind.validate().is_err(), "assertion failed");

        let mut too_many_after = ext;
        too_many_after.after = (0..=MAX_AFTER).map(|i| make_hash(9, i as u64)).collect();
        prop_assert!(too_many_after.validate().is_err(), "assertion failed");
    }
}
