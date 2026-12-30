//! Property-based tests for `id_store::thread_text` command grammar, formatting, and rendering.
//!
//! Run `205002` (`Gemini` generic runtime, `2026-12-26T20:50:02Z` / `2026-12-26T14:50:02-06:00`).
//! Audits `pkgs/id/crates/id-store/src/thread_text.rs` (`Refs #4405, #20785`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::waiting::AuthorKey;
use id_store::chat::{ChatLink, ChatLinkKind};
use id_store::chat_anchor::ObjectRef;
use id_store::thread_resolution::{
    ChatProposal, ChatProposalRejection, ChatProposalWithdrawal, ChatResolution, ThreadEvent,
    ThreadProjection,
};
use id_store::thread_text::{
    ThreadCommand, ThreadTextError, USAGE, format_command, parse_command, render_projection,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn arb_hash() -> impl Strategy<Value = Hash> {
    prop::array::uniform32(any::<u8>()).prop_map(Hash::from_bytes)
}

fn arb_author() -> impl Strategy<Value = AuthorKey> {
    prop::array::uniform32(any::<u8>())
}

fn arb_object_ref() -> impl Strategy<Value = ObjectRef> {
    (arb_hash(), arb_author()).prop_map(|(id, author)| ObjectRef::new(id, author))
}

fn arb_valid_hint() -> impl Strategy<Value = Option<String>> {
    prop::option::of("[A-Za-z0-9._:/-]{1,24}")
}

fn arb_blob_link() -> impl Strategy<Value = ChatLink> {
    (arb_hash(), arb_author(), arb_valid_hint()).prop_map(|(hash, author, hint)| ChatLink {
        kind: ChatLinkKind::Blob,
        hash,
        author,
        hint,
    })
}

fn arb_valid_command() -> impl Strategy<Value = ThreadCommand> {
    prop_oneof![
        arb_hash().prop_map(|proposal| ThreadCommand::Accept { proposal }),
        arb_hash().prop_map(|proposal| {
            ThreadCommand::event(ThreadEvent::Withdrawal(ChatProposalWithdrawal { proposal }))
        }),
        (arb_hash(), arb_blob_link()).prop_map(|(proposal, reason)| {
            ThreadCommand::event(ThreadEvent::Rejection(ChatProposalRejection {
                proposal,
                reason,
            }))
        }),
        (arb_hash(), arb_object_ref(), arb_hash()).prop_map(|(thread, object, edit)| {
            ThreadCommand::event(ThreadEvent::Resolution(ChatResolution::edit(
                thread, object, edit,
            )))
        }),
        (arb_hash(), arb_blob_link()).prop_map(|(thread, summary)| {
            ThreadCommand::event(ThreadEvent::Resolution(
                ChatResolution::decision(thread, summary).expect("valid blob link"),
            ))
        }),
        arb_hash().prop_map(|thread| {
            ThreadCommand::event(ThreadEvent::Resolution(ChatResolution::no_action(thread)))
        }),
        (
            arb_object_ref(),
            arb_hash(),
            arb_blob_link(),
            arb_hash(),
            prop::option::of(arb_hash()),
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
    ]
}

proptest! {
    #[test]
    fn format_then_parse_round_trips_every_valid_command(cmd in arb_valid_command()) {
        let formatted = format_command(&cmd).expect("valid command must format");
        let parsed = parse_command(&formatted).expect("formatted command must parse");
        prop_assert_eq!(parsed, cmd);
    }

    #[test]
    fn whitespace_variations_parse_identically(
        cmd in arb_valid_command(),
        pad in "[ \t]{1,4}",
    ) {
        let formatted = format_command(&cmd).expect("valid command must format");
        let spaced = format!(
            "{pad}{}{pad}",
            formatted.split_whitespace().collect::<Vec<_>>().join(&pad)
        );
        let parsed = parse_command(&spaced).expect("whitespace-padded command must parse");
        prop_assert_eq!(parsed, cmd);
    }

    #[test]
    fn format_rejects_empty_or_whitespace_blob_hints(
        proposal in arb_hash(),
        hash in arb_hash(),
        author in arb_author(),
        bad_hint in prop_oneof![Just(String::new()), "[a-z]{1,4} [a-z]{1,4}", Just("\t".to_owned())],
    ) {
        let cmd = ThreadCommand::event(ThreadEvent::Rejection(ChatProposalRejection {
            proposal,
            reason: ChatLink {
                kind: ChatLinkKind::Blob,
                hash,
                author,
                hint: Some(bad_hint),
            },
        }));
        let err = format_command(&cmd).expect_err("empty/whitespace hint must fail");
        prop_assert!(matches!(err, ThreadTextError::Syntax(_)));
    }

    #[test]
    fn arbitrary_lines_never_panic_parse_command(line in ".*") {
        let _ = parse_command(&line);
    }

    #[test]
    fn empty_or_whitespace_only_lines_fail_with_syntax_error(ws in "[ \t\r\n]{0,16}") {
        let err = parse_command(&ws).expect_err("blank line must fail");
        prop_assert!(matches!(err, ThreadTextError::Syntax(_)));
    }
}

#[test]
fn usage_lists_all_five_verbs_and_empty_projection_renders_empty() {
    for verb in ["propose", "resolve", "reject", "withdraw", "accept"] {
        assert!(USAGE.contains(verb), "USAGE missing verb {verb}");
    }
    let empty = ThreadProjection::default();
    assert_eq!(render_projection(&empty, &|_| None), "");
}
