#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests for `chat`, `chat_anchor`,
//! `talk_page`, and `thread_resolution`.

use id_store::chat::{
    CHAT_MESSAGE_KIND, ChatError, ChatLink, ChatLinkKind, ChatMessage, ChatRateConfig, MAX_HINT_BYTES,
    SendRate, is_chat_message_kind,
};
use id_store::chat_anchor::{
    AnchorRelation, CHAT_ANCHOR_KIND, ObjectRef, PartAnchor, PartSelector, is_chat_anchor_kind,
};
use id_store::thread_resolution::{
    CHAT_PROPOSAL_KIND, CHAT_PROPOSAL_REJECTION_KIND, CHAT_PROPOSAL_WITHDRAWAL_KIND,
    CHAT_RESOLUTION_KIND, ChatProposal, ChatProposalRejection, ChatProposalWithdrawal,
    ChatResolution, ThreadEvent, check_thread_event, is_thread_event_kind,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn arb_hash() -> impl Strategy<Value = Hash> {
    any::<[u8; 32]>().prop_map(|bytes| Hash::digest(&bytes))
}

proptest! {
    #[test]
    fn chat_message_and_blob_link_roundtrip_and_tamper_detection(
        text in "[a-zA-Z0-9 ,.!?]{1,128}",
        payload in prop::collection::vec(any::<u8>(), 1..=128),
        author in any::<[u8; 32]>(),
        hint in prop::option::of("[a-z0-9._-]{1,32}"),
        flip_idx in any::<usize>(),
    ) {
        let link = ChatLink {
            kind: ChatLinkKind::Blob,
            hash: Hash::digest(&payload),
            author,
            hint,
        };
        prop_assert!(link.check().is_ok());
        prop_assert!(link.verify_blob(&payload).is_ok());
        prop_assert_eq!(link.holders(), vec![author]);

        let mut tampered = payload.clone();
        let idx = flip_idx % tampered.len();
        tampered[idx] ^= 0xAA;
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
    }

    #[test]
    fn chat_link_oversize_hint_rejected(
        extra in 1usize..=64,
        hash in arb_hash(),
        author in any::<[u8; 32]>(),
    ) {
        let link = ChatLink {
            kind: ChatLinkKind::Blob,
            hash,
            author,
            hint: Some("x".repeat(MAX_HINT_BYTES + extra)),
        };
        prop_assert!(link.check().is_err());
    }

    #[test]
    fn chat_send_rate_enforces_window_budget(
        max in 1usize..=8,
        window_ms in 10u64..=1_000,
        base_ms in 0u64..=100_000,
    ) {
        let mut limiter = SendRate::new(ChatRateConfig { max, window_ms });
        for _ in 0..max {
            prop_assert!(limiter.admit(base_ms));
        }
        prop_assert!(!limiter.admit(base_ms));
        prop_assert!(limiter.admit(base_ms.saturating_add(window_ms)));
    }

    #[test]
    fn part_anchor_v1_roundtrip_for_text_range_and_block(
        rev in arb_hash(),
        part_id in "[a-z0-9_-]{1,24}",
        block_id in "[a-z0-9_-]{1,24}",
        start in 0u64..=10_000,
        len in 1u64..=10_000,
    ) {
        let text_anchor = PartAnchor {
            origin_revision_id: rev,
            selector: PartSelector::TextRange {
                part_id: part_id.clone(),
                start,
                end: start + len,
            },
        };
        prop_assert!(text_anchor.check().is_ok());
        let encoded = text_anchor.encode_v1();
        let parsed = PartAnchor::parse_v1(&encoded).unwrap();
        prop_assert_eq!(parsed, text_anchor);

        let block_anchor = PartAnchor {
            origin_revision_id: rev,
            selector: PartSelector::Block { part_id, block_id },
        };
        prop_assert!(block_anchor.check().is_ok());
        let encoded_block = block_anchor.encode_v1();
        let parsed_block = PartAnchor::parse_v1(&encoded_block).unwrap();
        prop_assert_eq!(parsed_block, block_anchor);
    }

    #[test]
    fn part_selector_non_increasing_range_rejected(
        part_id in "[a-z0-9_-]{1,16}",
        end in 0u64..=10_000,
        delta in 0u64..=10_000,
    ) {
        let selector = PartSelector::TextRange {
            part_id,
            start: end + delta,
            end,
        };
        prop_assert!(selector.check().is_err());
    }

    #[test]
    fn thread_event_kind_alignment_and_check_contract(
        thread in arb_hash(),
        object_id in arb_hash(),
        edit_id in arb_hash(),
        base in arb_hash(),
        proposal_id in arb_hash(),
        author in any::<[u8; 32]>(),
        blob_payload in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let obj = ObjectRef::new(object_id, author);
        prop_assert_eq!(obj.object_hash(), object_id);

        let blob_link = ChatLink {
            kind: ChatLinkKind::Blob,
            hash: Hash::digest(&blob_payload),
            author,
            hint: None,
        };

        let events = vec![
            ThreadEvent::Resolution(ChatResolution::edit(thread, obj.clone(), edit_id)),
            ThreadEvent::Resolution(ChatResolution::decision(thread, blob_link.clone()).unwrap()),
            ThreadEvent::Resolution(ChatResolution::no_action(thread)),
            ThreadEvent::Proposal(ChatProposal {
                object: obj,
                base,
                content: blob_link.clone(),
                thread,
                supersedes: None,
            }),
            ThreadEvent::Rejection(ChatProposalRejection {
                proposal: proposal_id,
                reason: blob_link,
            }),
            ThreadEvent::Withdrawal(ChatProposalWithdrawal {
                proposal: proposal_id,
            }),
        ];

        for ev in events {
            let kind = ev.kind();
            prop_assert!(is_thread_event_kind(kind));
            prop_assert!(ev.check().is_ok());
            prop_assert!(check_thread_event(kind, &ev).is_ok());
            prop_assert!(check_thread_event(CHAT_MESSAGE_KIND, &ev).is_err());
        }
    }
}

#[test]
fn chat_anchor_and_thread_kinds_and_relations_match_contract() {
    assert!(is_chat_message_kind(CHAT_MESSAGE_KIND));
    assert!(!is_chat_anchor_kind(CHAT_MESSAGE_KIND));
    assert!(!is_thread_event_kind(CHAT_MESSAGE_KIND));

    assert!(is_chat_anchor_kind(CHAT_ANCHOR_KIND));
    assert!(!is_chat_message_kind(CHAT_ANCHOR_KIND));
    assert!(!is_thread_event_kind(CHAT_ANCHOR_KIND));

    for kind in [
        CHAT_RESOLUTION_KIND,
        CHAT_PROPOSAL_KIND,
        CHAT_PROPOSAL_REJECTION_KIND,
        CHAT_PROPOSAL_WITHDRAWAL_KIND,
    ] {
        assert!(is_thread_event_kind(kind));
        assert!(!is_chat_message_kind(kind));
        assert!(!is_chat_anchor_kind(kind));
    }

    assert!(AnchorRelation::AnchoredToPart.needs_part());
    assert!(!AnchorRelation::About.needs_part());
    assert!(!AnchorRelation::DerivedFrom.needs_part());
    assert!(!AnchorRelation::TalkFor.needs_part());
}
