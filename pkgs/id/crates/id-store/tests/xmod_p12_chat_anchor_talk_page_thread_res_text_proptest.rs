//! Phase 12 cross-module property-based integration tests for `chat`,
//! `chat_anchor`, `talk_page`, `thread_resolution`, and `thread_text` (`Refs #4405`).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_docs)]

use id_store::chat::{
    CHAT_MESSAGE_KIND, ChatError, ChatLink, ChatLinkKind, ChatMessage, ChatRateConfig,
    MAX_HINT_BYTES, MAX_TEXT_BYTES, SendRate, is_chat_message_kind,
};
use id_store::chat_anchor::{
    CHAT_ANCHOR_KIND, PartAnchor, PartSelector, is_chat_anchor_kind,
};
use id_store::talk_page::{
    ChangeKind, MAX_BODY_BYTES, MAX_OBJECT_ID_BYTES, MAX_REFS, MAX_SUMMARY_BYTES, RedactionReason,
    TALK_POST_KIND,
};
use id_store::thread_resolution::{
    CHAT_PROPOSAL_KIND, CHAT_PROPOSAL_REJECTION_KIND, CHAT_PROPOSAL_WITHDRAWAL_KIND,
    CHAT_RESOLUTION_KIND, is_thread_event_kind,
};
use id_store::thread_text::{ThreadCommand, format_command, parse_command};
use p2panda_core::Hash;
use proptest::prelude::*;

fn arb_hash() -> impl Strategy<Value = Hash> {
    any::<[u8; 32]>().prop_map(Hash::from_bytes)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `ChatMessage` and `ChatLink` must verify matching blob hashes, reject
    /// bit-flipped blobs with `ChatError::Hash`, and enforce hint/text limits.
    #[test]
    fn prop_chat_message_blob_verification_and_rate_window(
        text in "[a-zA-Z0-9 ,.!?]{1,96}",
        payload in prop::collection::vec(any::<u8>(), 1..=128),
        author in any::<[u8; 32]>(),
        hint in "[a-z0-9._-]{1,24}",
        flip_idx in any::<usize>(),
        max_rate in 1usize..=8,
        window_ms in 10u64..=1_000,
        base_ms in 0u64..=100_000,
    ) {
        prop_assert!(is_chat_message_kind(CHAT_MESSAGE_KIND));
        prop_assert!(is_chat_anchor_kind(CHAT_ANCHOR_KIND));
        prop_assume!(!text.trim().is_empty());

        let link = ChatLink {
            kind: ChatLinkKind::Blob,
            hash: Hash::digest(&payload),
            author,
            hint: Some(hint),
        };
        prop_assert!(link.check().is_ok());
        prop_assert!(link.verify_blob(&payload).is_ok());

        let mut tampered = payload.clone();
        let idx = flip_idx % tampered.len();
        tampered[idx] ^= 0x55;
        prop_assert_eq!(link.verify_blob(&tampered), Err(ChatError::Hash));

        let msg = ChatMessage::new(&text, vec![link]).unwrap();
        prop_assert!(msg.check().is_ok());
        prop_assert!(msg.text.len() <= MAX_TEXT_BYTES);

        let bad_hint = ChatLink {
            kind: ChatLinkKind::Blob,
            hash: Hash::digest(&payload),
            author,
            hint: Some("x".repeat(MAX_HINT_BYTES + 1)),
        };
        prop_assert!(bad_hint.check().is_err());

        let mut limiter = SendRate::new(ChatRateConfig { max: max_rate, window_ms });
        for _ in 0..max_rate {
            prop_assert!(limiter.admit(base_ms));
        }
        prop_assert!(!limiter.admit(base_ms));
        prop_assert!(limiter.admit(base_ms.saturating_add(window_ms)));
    }

    /// `talk_page` wire tokens (`ChangeKind`, `RedactionReason`) and
    /// `thread_resolution` event kinds must round-trip losslessly and reject
    /// unknown tokens.
    #[test]
    fn prop_talk_page_tokens_and_thread_event_kinds(
        unknown in "[A-Z]{4,16}",
        rev in arb_hash(),
        part_id in "[a-z0-9_-]{1,24}",
        start in 0u64..=5_000,
        len in 1u64..=5_000,
    ) {
        prop_assert!(!TALK_POST_KIND.is_empty());
        prop_assert!(MAX_OBJECT_ID_BYTES > 0);
        prop_assert!(MAX_BODY_BYTES > 0);
        prop_assert!(MAX_SUMMARY_BYTES > 0);
        prop_assert!(MAX_REFS > 0);

        for kind in ChangeKind::ALL {
            prop_assert_eq!(ChangeKind::from_token(kind.token()), Some(kind));
        }
        prop_assert_eq!(ChangeKind::from_token(&unknown), None);

        for reason in RedactionReason::ALL {
            prop_assert_eq!(RedactionReason::from_token(reason.token()), Some(reason));
        }
        prop_assert_eq!(RedactionReason::from_token(&unknown), None);

        prop_assert!(is_thread_event_kind(CHAT_PROPOSAL_KIND));
        prop_assert!(is_thread_event_kind(CHAT_PROPOSAL_REJECTION_KIND));
        prop_assert!(is_thread_event_kind(CHAT_PROPOSAL_WITHDRAWAL_KIND));
        prop_assert!(is_thread_event_kind(CHAT_RESOLUTION_KIND));
        prop_assert!(!is_thread_event_kind(&unknown));

        let anchor = PartAnchor {
            origin_revision_id: rev,
            selector: PartSelector::TextRange {
                part_id,
                start,
                end: start + len,
            },
        };
        prop_assert_eq!(anchor.origin_revision_id, rev);
    }

    /// `thread_text::format_command` and `parse_command` must round-trip
    /// structured slash commands cleanly.
    #[test]
    fn prop_thread_text_command_roundtrip(
        summary in "[a-zA-Z0-9 _-]{1,48}",
    ) {
        let trimmed = summary.trim().to_string();
        prop_assume!(!trimmed.is_empty());

        let hex = |b: u8| format!("{b:02x}").repeat(32);
        let seed = trimmed.as_bytes()[0];
        let line = format!(
            "propose {}/{} base {} content {}/{} thread {}",
            hex(seed), hex(seed.wrapping_add(1)), hex(seed.wrapping_add(2)),
            hex(seed.wrapping_add(3)), hex(seed.wrapping_add(4)), hex(seed.wrapping_add(5))
        );
        let cmd = parse_command(&line).expect("valid propose line");
        let rendered = format_command(&cmd).expect("render command");
        prop_assert_eq!(parse_command(&rendered), Ok(cmd));
    }
}
