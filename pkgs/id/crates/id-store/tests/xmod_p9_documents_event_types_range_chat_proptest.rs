//! Cross-module property-based integration tests for `documents`,
//! `event_types`, `range`, and `chat`.
//!
//! Validates:
//! - [`DocumentRef::for_bytes`] media-type length bounds, content verification,
//!   and size/hash mismatch detection.
//! - [`Chain::encode`]/[`Chain::decode`] and [`Block::key`]/[`Block::encode`]/
//!   [`Block::decode`] lossless round-trips, exclusive-expiry boundaries, and
//!   corrupt-buffer rejection.
//! - [`range::KEY_LEN`], [`range::Key`], and [`range::Id`] wire-size contracts.
//! - [`ChatMessage`], [`ChatLink`], and [`SendRate`] length caps, blob hash
//!   verification, and sliding-window admission invariants.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::mem::size_of;

use id_store::chat::{
    ChatError, ChatLink, ChatLinkKind, ChatMessage, ChatRateConfig, MAX_HINT_BYTES,
    MAX_TEXT_BYTES, SendRate,
};
use id_store::documents::{DocumentError, DocumentRef, MAX_MEDIA_TYPE_BYTES};
use id_store::event_types::{Block, BlockKind, Chain, StoreError, be_u64, hash_of};
use id_store::range::{Id, KEY_LEN, Key};
use p2panda_core::Hash;
use proptest::prelude::*;

fn arb_block_kind() -> impl Strategy<Value = BlockKind> {
    let valid_kinds: Vec<BlockKind> = (0u8..=255u8)
        .filter_map(BlockKind::from_tag)
        .collect();
    prop::sample::select(valid_kinds)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `DocumentRef::for_bytes` must accept valid media types up to
    /// `MAX_MEDIA_TYPE_BYTES`, verify exact payloads, reject tampered bytes,
    /// and reject empty or oversized media types.
    #[test]
    fn prop_document_ref_roundtrip_and_tamper_detection(
        subtype in "[a-z0-9.-]{1,24}",
        body in prop::collection::vec(any::<u8>(), 1..=128),
        flip_idx in any::<prop::sample::Index>(),
    ) {
        let media_type = format!("application/{subtype}");
        let doc = DocumentRef::for_bytes(&media_type, &body).unwrap();
        prop_assert_eq!(doc.size, u64::try_from(body.len()).unwrap());
        prop_assert!(doc.check().is_ok(), "assertion failed");
        prop_assert!(doc.verify_content(&body).is_ok(), "assertion failed");
        let blob_hash = doc.blob_hash();
        prop_assert_eq!(blob_hash.as_bytes(), doc.content.as_bytes());

        // Single-bit flip must fail with DocumentError::Hash.
        let mut tampered = body.clone();
        let idx = flip_idx.index(tampered.len());
        tampered[idx] ^= 0x01;
        prop_assert_eq!(doc.verify_content(&tampered), Err(DocumentError::Hash));

        // Truncated payload must fail with DocumentError::Size.
        let truncated = &body[..body.len() - 1];
        prop_assert_eq!(
            doc.verify_content(truncated),
            Err(DocumentError::Size {
                named: doc.size,
                actual: u64::try_from(truncated.len()).unwrap(),
            })
        );

        prop_assert!(matches!(
            DocumentRef::for_bytes("", &body),
            Err(DocumentError::MediaType(_))
        ), "assertion failed");
        let too_long = "a".repeat(MAX_MEDIA_TYPE_BYTES + 1);
        prop_assert!(matches!(
            DocumentRef::for_bytes(&too_long, &body),
            Err(DocumentError::MediaType(_))
        ), "assertion failed");
    }

    /// `Chain::encode` and `Chain::decode` must round-trip losslessly for both
    /// empty (`next_seq == 0`) and populated (`next_seq > 0`) chains, and reject
    /// invalid lengths or unknown frozen flags.
    #[test]
    fn prop_event_types_chain_codec_roundtrip_and_corruption(
        next_seq in 0u64..=1_000_000u64,
        head_seed in prop::collection::vec(any::<u8>(), 1..=32),
        frozen in any::<bool>(),
        bad_flag in 2u8..=255u8,
    ) {
        let head = if next_seq == 0 {
            None
        } else {
            Some(Hash::digest(&head_seed))
        };
        let chain = Chain {
            next_seq: u32::try_from(next_seq).unwrap(),
            head,
            frozen,
        };
        let encoded = chain.encode();
        let decoded = Chain::decode(&encoded).unwrap();
        prop_assert_eq!(decoded, chain);

        let mut corrupted = encoded;
        corrupted[40] = bad_flag;
        prop_assert!(matches!(
            Chain::decode(&corrupted),
            Err(StoreError::Corrupt(_))
        ), "assertion failed");
        prop_assert!(matches!(
            Chain::decode(&encoded[..encoded.len() - 1]),
            Err(StoreError::Corrupt(_))
        ), "assertion failed");

        let digest = Hash::digest(&head_seed);
        prop_assert_eq!(hash_of(digest.as_bytes()).unwrap(), digest);
        prop_assert_eq!(be_u64(&next_seq.to_be_bytes()).unwrap(), next_seq);
    }

    /// `Block::key`/`encode`/`decode` must round-trip losslessly, enforce
    /// exclusive expiry (`expiry > now_ms`), and reject empty keys or truncated
    /// value buffers.
    #[test]
    fn prop_event_types_block_codec_and_exclusive_expiry(
        kind in arb_block_kind(),
        value in prop::collection::vec(any::<u8>(), 1..=32),
        added_at_ms in 0u64..=10_000_000u64,
        reason in "[a-zA-Z0-9 _.-]{0,48}",
        expires_at_ms in prop::option::of(1u64..=10_000_000u64),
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
        prop_assert_eq!(decoded, block.clone());

        match block.expires_at_ms {
            Some(exp) => {
                prop_assert!(block.is_active(exp - 1), "assertion failed");
                prop_assert!(!block.is_active(exp), "assertion failed");
                prop_assert!(!block.is_active(exp.saturating_add(1)), "assertion failed");
            }
            None => {
                prop_assert!(block.is_active(u64::MAX), "assertion failed");
            }
        }

        prop_assert!(matches!(
            Block::decode(&[], &encoded),
            Err(StoreError::Corrupt(_))
        ), "assertion failed");
        prop_assert!(matches!(
            Block::decode(&key, &encoded[..4]),
            Err(StoreError::Corrupt(_))
        ), "assertion failed");

        // Wire-size contract for range types.
        prop_assert_eq!(KEY_LEN, 72);
        prop_assert_eq!(size_of::<Key>(), 72);
        prop_assert_eq!(size_of::<Id>(), 32);
    }

    /// `ChatMessage`, `ChatLink`, and `SendRate` must enforce byte limits,
    /// blob integrity, and sliding-window admission bounds.
    #[test]
    fn prop_chat_message_link_and_send_rate_bounds(
        text in "[a-zA-Z0-9 ]{1,64}",
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        max_msgs in 1usize..=6usize,
        window_ms in 100u64..=2_000u64,
        base_ts in 1_000u64..=50_000u64,
    ) {
        let link = ChatLink {
            kind: ChatLinkKind::Blob,
            hash: Hash::digest(&payload),
            author: [3u8; 32],
            hint: Some("clip.bin".to_owned()),
        };
        prop_assert!(link.check().is_ok(), "assertion failed");
        prop_assert!(link.verify_blob(&payload).is_ok(), "assertion failed");

        let msg = ChatMessage::new(&text, vec![link]).unwrap();
        prop_assert_eq!(msg.text, text);
        prop_assert!(msg.check().is_ok(), "assertion failed");

        let oversized_text = "x".repeat(MAX_TEXT_BYTES + 1);
        prop_assert!(ChatMessage::new(&oversized_text, Vec::new()).is_err(), "assertion failed");

        let oversized_hint = ChatLink {
            kind: ChatLinkKind::Blob,
            hash: Hash::digest(&payload),
            author: [3u8; 32],
            hint: Some("h".repeat(MAX_HINT_BYTES + 1)),
        };
        prop_assert!(matches!(oversized_hint.check(), Err(ChatError::Hint(_))), "assertion failed");

        let mut rate = SendRate::new(ChatRateConfig {
            max: max_msgs,
            window_ms,
        });
        for i in 0..max_msgs {
            prop_assert!(rate.admit(base_ts + i as u64), "assertion failed");
        }
        // Within the same window, the (max + 1)-th message is rejected.
        prop_assert!(!rate.admit(base_ts + max_msgs as u64), "assertion failed");
        // After the window elapses, admission reopens.
        prop_assert!(rate.admit(base_ts + window_ms + max_msgs as u64 + 1), "assertion failed");
    }
}
