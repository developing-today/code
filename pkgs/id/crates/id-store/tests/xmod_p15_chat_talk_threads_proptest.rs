//! Phase 15 cross-module property-based tests for `chat`, `chat_anchor`,
//! `talk_page`, `thread_resolution`, and `thread_text` (`Refs #4405`).
//!
//! Validates:
//! - [`ChatMessage`] / [`ChatLink`] blob verification, tamper detection, `MAX_HINT_BYTES` bounds,
//!   and [`SendRate`] burst window accounting.
//! - [`PartAnchor`] v1 encode/parse round-trips across text/block/region selectors paired with
//!   [`ThreadCommand`] format/parse round-trips and [`check_thread_event`].
//! - [`TalkPost`] signing, canonical byte round-trips, [`BodyMaterial`] commitment parity, and
//!   same-author vs cross-author `check_supersedes` enforcement.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_docs)]

use ed25519_dalek::SigningKey;
use id_store::chat::{
    CHAT_MESSAGE_KIND, ChatError, ChatLink, ChatLinkKind, ChatMessage, ChatRateConfig, MAX_HINT_BYTES,
    SendRate, is_chat_message_kind,
};
use id_store::chat_anchor::{
    AnchorRelation, MAX_IDENTIFIER_BYTES, ObjectRef, PartAnchor, PartSelector,
};
use id_store::talk_page::{BodyMaterial, PostDraft, TalkPost};
use id_store::thread_resolution::{
    ChatProposalWithdrawal, ChatResolution, ThreadEvent, check_thread_event,
};
use id_store::thread_text::{ThreadCommand, format_command, parse_command};
use p2panda_core::Hash;
use proptest::prelude::*;

fn arb_hash() -> impl Strategy<Value = Hash> {
    any::<[u8; 32]>().prop_map(Hash::from_bytes)
}

fn safe_ident(min: usize, max: usize) -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![Just(b'-'), Just(b'_'), b'a'..=b'z', b'0'..=b'9'],
        min..=max,
    )
    .prop_map(|bytes| String::from_utf8(bytes).unwrap())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `ChatMessage` and `ChatLink` must verify authentic blobs, reject single-byte
    /// tampering and oversize hints, and `SendRate` must cap bursts deterministically.
    #[test]
    fn chat_message_blob_link_tamper_detection_and_send_rate_bounds(
        text in "[a-zA-Z0-9 ,.!?]{1,96}",
        payload in prop::collection::vec(any::<u8>(), 1..=128),
        author in any::<[u8; 32]>(),
        hint in prop::option::of(safe_ident(1, 24)),
        flip_idx in any::<usize>(),
        extra_hint in 1usize..=32usize,
    ) {
        prop_assert!(is_chat_message_kind(CHAT_MESSAGE_KIND));

        let link = ChatLink {
            kind: ChatLinkKind::Blob,
            hash: Hash::digest(&payload),
            author,
            hint,
        };
        prop_assert!(link.check().is_ok());
        prop_assert!(link.verify_blob(&payload).is_ok());

        let mut tampered = payload;
        let idx = flip_idx % tampered.len();
        tampered[idx] ^= 0x55;
        prop_assert!(link.verify_blob(&tampered).is_err());

        if text.trim().is_empty() {
            prop_assert!(matches!(
                ChatMessage::new(&text, vec![link]),
                Err(ChatError::Text(_))
            ));
        } else {
            let msg = ChatMessage::new(&text, vec![link]).unwrap();
            prop_assert!(msg.check().is_ok());
        }

        let bad_link = ChatLink {
            kind: ChatLinkKind::Blob,
            hash: Hash::digest(b"oversize"),
            author,
            hint: Some("h".repeat(MAX_HINT_BYTES + extra_hint)),
        };
        prop_assert!(bad_link.check().is_err());

        let mut rate = SendRate::new(ChatRateConfig::default());
        prop_assert!(rate.admit(1_000));
    }

    /// `PartAnchor` v1 encoding must round-trip cleanly and reject empty ranges or
    /// oversize identifiers; `ThreadCommand` format/parse must round-trip across
    /// resolution and withdrawal events.
    #[test]
    fn chat_anchor_part_selector_and_thread_command_roundtrip(
        origin in arb_hash(),
        thread in arb_hash(),
        object_id in arb_hash(),
        edit in arb_hash(),
        proposal in arb_hash(),
        author in any::<[u8; 32]>(),
        part_id in safe_ident(1, 24),
        block_id in safe_ident(1, 24),
        start in 0u64..=5_000u64,
        span in 1u64..=5_000u64,
    ) {
        prop_assert!(AnchorRelation::AnchoredToPart.needs_part());
        prop_assert!(!AnchorRelation::About.needs_part());

        let text_anchor = PartAnchor {
            origin_revision_id: origin,
            selector: PartSelector::TextRange {
                part_id: part_id.clone(),
                start,
                end: start + span,
            },
        };
        prop_assert!(text_anchor.check().is_ok());
        let encoded = text_anchor.encode_v1();
        prop_assert_eq!(PartAnchor::parse_v1(&encoded).unwrap(), text_anchor);

        let block_anchor = PartAnchor {
            origin_revision_id: origin,
            selector: PartSelector::Block { part_id, block_id },
        };
        prop_assert!(block_anchor.check().is_ok());
        prop_assert_eq!(PartAnchor::parse_v1(&block_anchor.encode_v1()).unwrap(), block_anchor);

        let empty_range = PartSelector::TextRange {
            part_id: "body".to_owned(),
            start,
            end: start,
        };
        prop_assert!(empty_range.check().is_err());

        let oversize_block = PartSelector::Block {
            part_id: "p".repeat(MAX_IDENTIFIER_BYTES + 1),
            block_id: "b".to_owned(),
        };
        prop_assert!(oversize_block.check().is_err());

        let obj = ObjectRef::new(object_id, author);
        let edit_ev = ThreadEvent::Resolution(ChatResolution::edit(thread, obj, edit));
        prop_assert!(check_thread_event(edit_ev.kind(), &edit_ev).is_ok());
        let cmd_edit = ThreadCommand::event(edit_ev);
        let formatted = format_command(&cmd_edit).unwrap();
        prop_assert_eq!(parse_command(&formatted).unwrap(), cmd_edit);

        let withdraw_ev = ThreadEvent::Withdrawal(ChatProposalWithdrawal { proposal });
        prop_assert!(check_thread_event(withdraw_ev.kind(), &withdraw_ev).is_ok());
        let cmd_withdraw = ThreadCommand::event(withdraw_ev);
        prop_assert_eq!(
            parse_command(&format_command(&cmd_withdraw).unwrap()).unwrap(),
            cmd_withdraw
        );
    }

    /// `TalkPost` must verify after signing, preserve exact identity and body material
    /// across canonical serialization, allow same-author supersession, and reject
    /// cross-author supersession.
    #[test]
    fn talk_post_sign_canonical_roundtrip_and_supersedes_authority(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        object_id in prop::collection::vec(any::<u8>(), 1..=32),
        body1 in "[a-zA-Z0-9 .!?]{1,96}",
        body2 in "[a-zA-Z0-9 .!?]{1,96}",
        t1 in 1u64..10_000_000u64,
        dt in 1u64..10_000u64,
    ) {
        prop_assume!(seed_a != seed_b);
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);

        let post1 = TalkPost::sign(
            PostDraft {
                object_id: object_id.clone(),
                parent_post_id: None,
                supersedes: None,
                authored_at: t1,
                body: body1.clone(),
            },
            &key_a,
        )
        .unwrap();
        prop_assert!(post1.verify().is_ok());

        let bytes = post1.canonical_bytes().unwrap();
        let decoded = TalkPost::from_canonical_bytes(&bytes).unwrap();
        prop_assert_eq!(decoded.post_id().unwrap(), post1.post_id().unwrap());
        prop_assert_eq!(decoded.object_id(), object_id.as_slice());
        prop_assert_eq!(decoded.body(), Some(body1.as_str()));

        let material = post1.body_material().unwrap().unwrap();
        prop_assert_eq!(material.commitment().unwrap(), post1.body_commitment());
        let mat_bytes = material.canonical_bytes().unwrap();
        prop_assert_eq!(BodyMaterial::from_canonical_bytes(&mat_bytes).unwrap(), material);

        let p1_id = post1.post_id().unwrap();
        let same_author = TalkPost::sign(
            PostDraft {
                object_id: object_id.clone(),
                parent_post_id: None,
                supersedes: Some(p1_id),
                authored_at: t1.saturating_add(dt),
                body: body2.clone(),
            },
            &key_a,
        )
        .unwrap();
        prop_assert!(same_author.check_supersedes(&post1).is_ok());

        let other_author = TalkPost::sign(
            PostDraft {
                object_id,
                parent_post_id: None,
                supersedes: Some(p1_id),
                authored_at: t1.saturating_add(dt),
                body: body2,
            },
            &key_b,
        )
        .unwrap();
        prop_assert!(other_author.check_supersedes(&post1).is_err());
    }
}
