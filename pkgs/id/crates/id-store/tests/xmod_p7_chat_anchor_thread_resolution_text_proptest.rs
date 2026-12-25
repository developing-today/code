#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Phase 7 cross-module property-based tests for `chat`, `chat_anchor`,
//! `thread_resolution`, and `thread_text` (`Refs #4405`).

use id_store::chat::{
    CHAT_MESSAGE_KIND, ChatError, ChatLink, ChatLinkKind, ChatMessage, ChatRateConfig, ChatRecord,
    MAX_HINT_BYTES, MAX_LINKS, MAX_TEXT_BYTES, SendRate, is_chat_message_kind, project,
};
use id_store::chat_anchor::{
    AnchorRelation, MAX_IDENTIFIER_BYTES, ObjectRef, PartAnchor, PartSelector,
};
use id_store::thread_resolution::{
    ChatProposalWithdrawal, ChatResolution, ThreadEvent, check_thread_event,
};
use id_store::thread_text::{ThreadCommand, format_command, parse_command};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash_strategy() -> impl Strategy<Value = Hash> {
    any::<[u8; 32]>().prop_map(Hash::from_bytes)
}

fn safe_ident(min: usize, max: usize) -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![Just(b'-'), Just(b'_'), b'a'..=b'z', b'0'..=b'9'],
        min..=max,
    )
    .prop_map(|bytes| String::from_utf8(bytes).unwrap())
}

fn base64url_value(min: usize, max: usize) -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![
            b'A'..=b'Z',
            b'a'..=b'z',
            b'0'..=b'9',
            Just(b'-'),
            Just(b'_')
        ],
        min..=max,
    )
    .prop_map(|bytes| String::from_utf8(bytes).unwrap())
}

proptest! {
    #[test]
    fn chat_message_new_always_passes_check_and_enforces_bounds(
        text in "[a-zA-Z0-9 ]{1,120}",
        blob_bytes in proptest::collection::vec(any::<u8>(), 0..=128),
        author in any::<[u8; 32]>(),
        hint in safe_ident(1, 32),
    ) {
        prop_assert!(is_chat_message_kind(CHAT_MESSAGE_KIND), "assertion failed");
        let trimmed = text.trim();
        prop_assume!(!trimmed.is_empty());

        let blob_hash = Hash::digest(&blob_bytes);
        let link = ChatLink {
            kind: ChatLinkKind::Blob,
            hash: blob_hash,
            author,
            hint: Some(hint),
        };
        prop_assert!(link.check().is_ok(), "assertion failed");
        prop_assert!(link.verify_blob(&blob_bytes).is_ok(), "assertion failed");
        prop_assert_eq!(link.holders(), vec![author]);

        let mut tampered = blob_bytes.clone();
        tampered.push(0xFF);
        prop_assert_eq!(link.verify_blob(&tampered), Err(ChatError::Hash));

        let msg = ChatMessage::new(&text, vec![link]).unwrap();
        prop_assert!(msg.check().is_ok(), "assertion failed");
        prop_assert!(msg.text.len() <= MAX_TEXT_BYTES, "assertion failed");
    }

    #[test]
    fn chat_link_and_message_reject_oversize_inputs(
        author in any::<[u8; 32]>(),
        extra in 1usize..=32,
    ) {
        let too_long_text = "x".repeat(MAX_TEXT_BYTES + extra);
        prop_assert!(ChatMessage::new(&too_long_text, vec![]).is_err(), "assertion failed");

        let too_long_hint = ChatLink {
            kind: ChatLinkKind::Blob,
            hash: Hash::from_bytes([1u8; 32]),
            author,
            hint: Some("h".repeat(MAX_HINT_BYTES + extra)),
        };
        prop_assert!(too_long_hint.check().is_err(), "assertion failed");

        let too_many_links: Vec<ChatLink> = (0..=(MAX_LINKS))
            .map(|i| {
                let mut h = [0u8; 32];
                h[0] = (i & 0xFF) as u8;
                ChatLink {
                    kind: ChatLinkKind::Event,
                    hash: Hash::from_bytes(h),
                    author,
                    hint: None,
                }
            })
            .collect();
        prop_assert!(ChatMessage::new("ok", too_many_links).is_err(), "assertion failed");
    }

    #[test]
    fn send_rate_sliding_window_enforces_max_and_recovers(
        max in 1usize..=8,
        window_ms in 10u64..=1_000,
        start_ms in 0u64..=1_000_000,
    ) {
        let mut limiter = SendRate::new(ChatRateConfig { max, window_ms });
        for _ in 0..max {
            prop_assert!(limiter.admit(start_ms), "assertion failed");
        }
        prop_assert!(!limiter.admit(start_ms), "assertion failed");
        prop_assert!(!limiter.admit(start_ms + window_ms - 1), "assertion failed");
        prop_assert!(limiter.admit(start_ms + window_ms), "assertion failed");
    }

    #[test]
    fn chat_project_is_permutation_invariant_and_idempotent(
        ids in proptest::collection::vec(any::<[u8; 32]>(), 1..=8),
        author in any::<[u8; 32]>(),
    ) {
        let records: Vec<ChatRecord> = ids
            .iter()
            .enumerate()
            .map(|(i, id_bytes)| ChatRecord {
                id: Hash::from_bytes(*id_bytes),
                author,
                after: vec![],
                backlink: None,
                message: ChatMessage::new(&format!("msg-{i}"), vec![]).unwrap(),
            })
            .collect();

        let forward = project(records.clone());
        let mut reversed = records.clone();
        reversed.reverse();
        let backward = project(reversed);
        prop_assert_eq!(
            forward.iter().map(|r| r.id).collect::<Vec<_>>(),
            backward.iter().map(|r| r.id).collect::<Vec<_>>(),
        );

        let mut doubled = records.clone();
        doubled.extend(records);
        let deduped = project(doubled);
        prop_assert_eq!(deduped.len(), forward.len());
    }

    #[test]
    fn part_anchor_encode_parse_v1_roundtrips(
        origin in hash_strategy(),
        part_id in safe_ident(1, 32),
        block_id in safe_ident(1, 32),
        selector_type in safe_ident(1, 24),
        region_val in base64url_value(1, 48),
        start in 0u64..=10_000,
        span in 1u64..=10_000,
    ) {
        prop_assert!(AnchorRelation::AnchoredToPart.needs_part(), "assertion failed");
        prop_assert!(!AnchorRelation::About.needs_part(), "assertion failed");

        let text_anchor = PartAnchor {
            origin_revision_id: origin,
            selector: PartSelector::TextRange {
                part_id: part_id.clone(),
                start,
                end: start + span,
            },
        };
        prop_assert!(text_anchor.check().is_ok(), "assertion failed");
        let enc_text = text_anchor.encode_v1();
        prop_assert_eq!(PartAnchor::parse_v1(&enc_text).unwrap(), text_anchor);

        let block_anchor = PartAnchor {
            origin_revision_id: origin,
            selector: PartSelector::Block {
                part_id: part_id.clone(),
                block_id,
            },
        };
        prop_assert!(block_anchor.check().is_ok(), "assertion failed");
        let enc_block = block_anchor.encode_v1();
        prop_assert_eq!(PartAnchor::parse_v1(&enc_block).unwrap(), block_anchor);

        let region_anchor = PartAnchor {
            origin_revision_id: origin,
            selector: PartSelector::Region {
                part_id: Some(part_id),
                selector_type,
                value: region_val,
            },
        };
        prop_assert!(region_anchor.check().is_ok(), "assertion failed");
        let enc_region = region_anchor.encode_v1();
        prop_assert_eq!(PartAnchor::parse_v1(&enc_region).unwrap(), region_anchor);

        // Inverted or empty range and oversize identifiers must fail closed.
        let bad_range = PartSelector::TextRange {
            part_id: "body".to_owned(),
            start,
            end: start,
        };
        prop_assert!(bad_range.check().is_err(), "assertion failed");

        let too_long_part = PartSelector::Block {
            part_id: "p".repeat(MAX_IDENTIFIER_BYTES + 1),
            block_id: "b1".to_owned(),
        };
        prop_assert!(too_long_part.check().is_err(), "assertion failed");
    }

    #[test]
    fn thread_text_format_and_parse_roundtrip_with_event_checks(
        thread in hash_strategy(),
        object_id in hash_strategy(),
        edit in hash_strategy(),
        proposal in hash_strategy(),
        author in any::<[u8; 32]>(),
    ) {
        let obj = ObjectRef::new(object_id, author);
        let edit_event = ThreadEvent::Resolution(ChatResolution::edit(thread, obj, edit));
        prop_assert!(check_thread_event(edit_event.kind(), &edit_event).is_ok(), "assertion failed");
        let cmd_edit = ThreadCommand::event(edit_event);
        let line_edit = format_command(&cmd_edit).unwrap();
        prop_assert_eq!(parse_command(&line_edit).unwrap(), cmd_edit);

        let no_action_event = ThreadEvent::Resolution(ChatResolution::no_action(thread));
        prop_assert!(check_thread_event(no_action_event.kind(), &no_action_event).is_ok(), "assertion failed");
        let cmd_no_action = ThreadCommand::event(no_action_event);
        let line_no_action = format_command(&cmd_no_action).unwrap();
        prop_assert_eq!(parse_command(&line_no_action).unwrap(), cmd_no_action);

        let withdraw_event = ThreadEvent::Withdrawal(ChatProposalWithdrawal { proposal });
        prop_assert!(check_thread_event(withdraw_event.kind(), &withdraw_event).is_ok(), "assertion failed");
        let cmd_withdraw = ThreadCommand::event(withdraw_event);
        let line_withdraw = format_command(&cmd_withdraw).unwrap();
        prop_assert_eq!(parse_command(&line_withdraw).unwrap(), cmd_withdraw);

        let cmd_accept = ThreadCommand::Accept { proposal };
        let line_accept = format_command(&cmd_accept).unwrap();
        prop_assert_eq!(parse_command(&line_accept).unwrap(), cmd_accept);
    }
}
