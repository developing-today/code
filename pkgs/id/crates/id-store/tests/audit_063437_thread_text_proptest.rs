#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_store::thread_text`
//! (run `063437`, Refs #4405, #20785).
//!
//! Covers:
//! - `format_command` -> `parse_command` round-trip invariance and arbitrary whitespace normalization.
//! - Rejection of empty or whitespace-bearing blob hints in `format_command` (`ThreadTextError::Syntax`).
//! - Rejection of hints exceeding `MAX_HINT_BYTES` in `parse_command` (`ThreadTextError::Event`).
//! - Fail-closed syntax error handling on unknown verbs, empty/whitespace lines, and malformed hex.

use id_store::chat::{ChatLink, ChatLinkKind, MAX_HINT_BYTES};
use id_store::chat_anchor::ObjectRef;
use id_store::thread_resolution::{
    ChatProposal, ChatProposalRejection, ChatProposalWithdrawal, ChatResolution, ThreadEvent,
};
use id_store::thread_text::{
    ThreadCommand, ThreadTextError, USAGE, format_command, parse_command,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn arb_hash() -> impl Strategy<Value = Hash> {
    any::<[u8; 32]>().prop_map(Hash::from_bytes)
}

fn arb_object() -> impl Strategy<Value = ObjectRef> {
    (arb_hash(), any::<[u8; 32]>()).prop_map(|(id, author)| ObjectRef::new(id, author))
}

fn arb_blob() -> impl Strategy<Value = ChatLink> {
    (
        arb_hash(),
        any::<[u8; 32]>(),
        proptest::option::of("[a-z0-9._:-]{1,32}"),
    )
        .prop_map(|(hash, author, hint)| ChatLink {
            kind: ChatLinkKind::Blob,
            hash,
            author,
            hint,
        })
}

fn arb_command() -> impl Strategy<Value = ThreadCommand> {
    prop_oneof![
        (
            arb_object(),
            arb_hash(),
            arb_blob(),
            arb_hash(),
            proptest::option::of(arb_hash()),
        )
            .prop_map(|(object, base, content, thread, supersedes)| {
                ThreadCommand::event(ThreadEvent::Proposal(ChatProposal {
                    object,
                    base,
                    content,
                    thread,
                    supersedes,
                }))
            }),
        (arb_hash(), arb_object(), arb_hash()).prop_map(|(thread, object, edit)| {
            ThreadCommand::event(ThreadEvent::Resolution(ChatResolution::edit(
                thread, object, edit,
            )))
        }),
        (arb_hash(), arb_blob()).prop_map(|(thread, summary)| {
            ThreadCommand::event(ThreadEvent::Resolution(
                ChatResolution::decision(thread, summary).unwrap(),
            ))
        }),
        arb_hash().prop_map(|thread| {
            ThreadCommand::event(ThreadEvent::Resolution(ChatResolution::no_action(thread)))
        }),
        (arb_hash(), arb_blob()).prop_map(|(proposal, reason)| {
            ThreadCommand::event(ThreadEvent::Rejection(ChatProposalRejection {
                proposal,
                reason,
            }))
        }),
        arb_hash().prop_map(|proposal| {
            ThreadCommand::event(ThreadEvent::Withdrawal(ChatProposalWithdrawal { proposal }))
        }),
        arb_hash().prop_map(|proposal| ThreadCommand::Accept { proposal }),
    ]
}

proptest! {
    #[test]
    fn prop_format_parse_roundtrip_and_whitespace_normalization(
        command in arb_command(),
        pad_spaces in 1usize..=4usize,
    ) {
        let canonical = format_command(&command).unwrap();
        prop_assert_eq!(parse_command(&canonical).unwrap(), command.clone());

        // Extra leading/trailing spaces and multi-space/tab separators must parse identically.
        let sep = format!("{}	", " ".repeat(pad_spaces));
        let padded = format!(
            "  {}  ",
            canonical.split_whitespace().collect::<Vec<_>>().join(&sep)
        );
        prop_assert_eq!(parse_command(&padded).unwrap(), command);
    }

    #[test]
    fn prop_whitespace_or_empty_hint_rejected_by_format_command(
        proposal_id in arb_hash(),
        blob_hash in arb_hash(),
        blob_author in any::<[u8; 32]>(),
        left in "[a-z0-9]{0,8}",
        right in "[a-z0-9]{0,8}",
        empty_hint in any::<bool>(),
    ) {
        let bad_hint = if empty_hint {
            String::new()
        } else {
            format!("{left} {right}")
        };
        let cmd = ThreadCommand::event(ThreadEvent::Rejection(ChatProposalRejection {
            proposal: proposal_id,
            reason: ChatLink {
                kind: ChatLinkKind::Blob,
                hash: blob_hash,
                author: blob_author,
                hint: Some(bad_hint),
            },
        }));
        prop_assert!(matches!(format_command(&cmd), Err(ThreadTextError::Syntax(_))));
    }

    #[test]
    fn prop_overlong_hint_rejected_as_event_error(
        thread in arb_hash(),
        blob_hash in arb_hash(),
        blob_author in any::<[u8; 32]>(),
        extra in 1usize..=32usize,
    ) {
        let long_hint = "x".repeat(MAX_HINT_BYTES + extra);
        let line = format!(
            "resolve {} decision {}/{}@{long_hint}",
            hex::encode(thread.as_bytes()),
            hex::encode(blob_hash.as_bytes()),
            hex::encode(blob_author),
        );
        prop_assert!(matches!(parse_command(&line), Err(ThreadTextError::Event(_))));
    }

    #[test]
    fn prop_unknown_verbs_and_malformed_hex_rejected_as_syntax_error(
        bad_verb in "[a-z]{1,10}".prop_filter(
            "must not be a valid verb",
            |v| !matches!(v.as_str(), "propose" | "resolve" | "reject" | "withdraw" | "accept")
        ),
        bad_hex in "[0-9a-f]{1,63}",
    ) {
        prop_assert_eq!(USAGE.lines().count(), 7);
        prop_assert!(matches!(parse_command("   	  "), Err(ThreadTextError::Syntax(_))));
        prop_assert!(matches!(
            parse_command(&format!("{bad_verb} {bad_hex}")),
            Err(ThreadTextError::Syntax(_))
        ));
        prop_assert!(matches!(
            parse_command(&format!("accept {bad_hex}")),
            Err(ThreadTextError::Syntax(_))
        ));
        prop_assert!(matches!(
            parse_command(&format!("withdraw {bad_hex}")),
            Err(ThreadTextError::Syntax(_))
        ));
    }
}
