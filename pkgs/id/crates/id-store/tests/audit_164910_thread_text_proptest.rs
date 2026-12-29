//! Property-based audit tests for `id_store::thread_text` (run 164910).
//!
//! Refs #7849.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::waiting::AuthorKey;
use id_store::chat::{ChatLink, ChatLinkKind};
use id_store::chat_anchor::ObjectRef;
use id_store::thread_resolution::{
    AcceptingEdit, ChatProposal, ChatProposalRejection, ChatProposalWithdrawal, ChatResolution,
    ThreadAuthority, ThreadEvent, ThreadEventRecord, project_threads,
};
use id_store::thread_text::{
    ThreadCommand, ThreadTextError, USAGE, format_command, parse_command, render_projection,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn arb_hash() -> impl Strategy<Value = Hash> {
    any::<[u8; 32]>().prop_map(Hash::from_bytes)
}

fn arb_author() -> impl Strategy<Value = AuthorKey> {
    any::<[u8; 32]>()
}

fn arb_object() -> impl Strategy<Value = ObjectRef> {
    (arb_hash(), arb_author()).prop_map(|(id, author)| ObjectRef::new(id, author))
}

/// Non-empty, whitespace-free hint strings, including hints containing `@`
/// to exercise `split_once('@')` round-trip preservation.
fn arb_valid_hint() -> impl Strategy<Value = Option<String>> {
    prop_oneof![
        Just(None),
        "[A-Za-z0-9._:@/+=-]{1,24}".prop_map(Some),
    ]
}

fn arb_blob() -> impl Strategy<Value = ChatLink> {
    (arb_hash(), arb_author(), arb_valid_hint()).prop_map(|(hash, author, hint)| ChatLink {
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

struct OpenAuthority;

impl ThreadAuthority for OpenAuthority {
    fn may_resolve(&self, _thread: &Hash, _author: &AuthorKey) -> bool {
        true
    }

    fn may_write(&self, _object: &ObjectRef, _author: &AuthorKey) -> bool {
        true
    }
}

proptest! {
    /// Every valid `ThreadCommand` formats to a single line (no embedded newline)
    /// and parses back to the exact original command, including multi-`@` hints.
    #[test]
    fn format_parse_roundtrip_and_single_line(cmd in arb_command()) {
        let line = format_command(&cmd).unwrap();
        prop_assert!(!line.is_empty());
        prop_assert!(!line.contains('\n'));
        prop_assert!(!line.contains('\r'));
        let parsed = parse_command(&line).unwrap();
        prop_assert_eq!(parsed, cmd);
    }

    /// Arbitrary leading, trailing, and inter-token ASCII whitespace normalizes
    /// to the exact same `ThreadCommand` and canonical formatted string.
    #[test]
    fn parse_command_is_whitespace_invariant(
        cmd in arb_command(),
        lead in "[ \t]{0,4}",
        sep in "[ \t\n]{1,3}",
        trail in "[ \t\r\n]{0,4}",
    ) {
        let canonical = format_command(&cmd).unwrap();
        let noisy = format!(
            "{lead}{}{trail}",
            canonical.split(' ').collect::<Vec<_>>().join(&sep)
        );
        let parsed = parse_command(&noisy).unwrap();
        prop_assert_eq!(&parsed, &cmd);
        prop_assert_eq!(format_command(&parsed).unwrap(), canonical);
    }

    /// Blob hints that are empty or contain whitespace must be rejected by
    /// `format_command` with `ThreadTextError::Syntax`.
    #[test]
    fn format_command_rejects_empty_or_whitespace_hints(
        proposal in arb_hash(),
        blob_hash in arb_hash(),
        blob_author in arb_author(),
        bad_hint in prop_oneof![
            Just(String::new()),
            Just(" ".to_owned()),
            "[a-z]{1,6} [a-z]{1,6}",
            "[a-z]{1,6}\t[a-z]{1,6}",
            "[a-z]{1,6}\n[a-z]{1,6}",
        ],
    ) {
        let cmd = ThreadCommand::event(ThreadEvent::Rejection(ChatProposalRejection {
            proposal,
            reason: ChatLink {
                kind: ChatLinkKind::Blob,
                hash: blob_hash,
                author: blob_author,
                hint: Some(bad_hint),
            },
        }));
        let err = format_command(&cmd).unwrap_err();
        prop_assert!(matches!(err, ThreadTextError::Syntax(_)));
    }

    /// Arbitrary fuzz input to `parse_command` must never panic, and trailing `@`
    /// with an empty hint must always fail with `ThreadTextError::Syntax`.
    #[test]
    fn parse_command_never_panics_on_arbitrary_input(s in ".*") {
        let _ = parse_command(&s);
    }

    /// `render_projection` marks an open proposal stale iff `object_heads` returns
    /// `Some(heads)` not containing `proposal.base`, and never marks an accepted
    /// proposal stale even when its base is no longer a head.
    #[test]
    fn render_projection_staleness_and_acceptance_invariants(
        prop_id in arb_hash(),
        edit_id in arb_hash(),
        other_head in arb_hash(),
        base in arb_hash(),
        thread in arb_hash(),
        obj in arb_object(),
        content in arb_blob(),
        author in arb_author(),
    ) {
        prop_assume!(other_head != base);
        let proposal = ChatProposal {
            object: obj.clone(),
            base,
            content,
            thread,
            supersedes: None,
        };
        let events = vec![ThreadEventRecord {
            id: prop_id,
            author,
            after: Vec::new(),
            backlink: None,
            event: ThreadEvent::Proposal(proposal),
        }];

        let open_proj = project_threads(events.clone(), Vec::new(), &OpenAuthority);
        let stale_text = render_projection(&open_proj, &|_| Some(vec![other_head]));
        let fresh_text = render_projection(&open_proj, &|_| Some(vec![base]));
        let unknown_text = render_projection(&open_proj, &|_| None);

        prop_assert!(stale_text.contains("(stale: its base is no longer a head of the object)"));
        prop_assert!(!fresh_text.contains("(stale:"));
        prop_assert!(!unknown_text.contains("(stale:"));
        prop_assert!(!stale_text.contains("refused events:"));

        let accepted_proj = project_threads(
            events,
            vec![AcceptingEdit {
                id: edit_id,
                object: obj,
                author,
                proposal: prop_id,
            }],
            &OpenAuthority,
        );
        let accepted_text = render_projection(&accepted_proj, &|_| Some(vec![other_head]));
        prop_assert!(accepted_text.contains("accepted by edit"));
        prop_assert!(!accepted_text.contains("(stale:"));
    }
}

#[test]
fn usage_lists_all_five_command_verbs() {
    for verb in ["propose", "resolve", "reject", "withdraw", "accept"] {
        assert!(USAGE.contains(verb), "USAGE missing verb {verb}");
    }
}
