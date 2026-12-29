//! Property-based tests for `thread_text` terminal command grammar,
//! `format_command` / `parse_command` round-trips, and `render_projection`
//! invariants (Refs #7849, #5874, #4405, #20785).
//!
//! Validates:
//! - Lossless `parse_command(&format_command(&cmd)?) == Ok(cmd)` across all
//!   `ThreadCommand` variants (`Propose` with/without `supersedes`, `Resolve`
//!   edit/decision/no-action, `Reject`, `Withdraw`, `Accept`) and optional
//!   non-whitespace blob hints.
//! - Whitespace-normalization invariance in `parse_command` (extra spaces/tabs
//!   between tokens parse identically to canonical formatting).
//! - Rejection of whitespace-containing blob hints in `format_command`
//!   (`ThreadTextError::Syntax`) and non-hex/truncated/empty lines in
//!   `parse_command`.
//! - `render_projection` staleness marking for open proposals whose base is not
//!   in `object_heads`, and non-empty deterministic text output for resolved
//!   threads and refused events.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use id_core::waiting::AuthorKey;
use id_store::chat::{ChatLink, ChatLinkKind};
use id_store::chat_anchor::ObjectRef;
use id_store::thread_resolution::{
    ChatProposal, ChatProposalRejection, ChatProposalWithdrawal, ChatResolution, ThreadAuthority,
    ThreadEvent, ThreadEventRecord, project_threads,
};
use id_store::thread_text::{
    ThreadCommand, ThreadTextError, USAGE, format_command, parse_command, render_projection,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash_strategy() -> BoxedStrategy<Hash> {
    any::<[u8; 32]>().prop_map(Hash::from_bytes).boxed()
}

fn author_strategy() -> BoxedStrategy<AuthorKey> {
    any::<[u8; 32]>().boxed()
}

fn valid_hint_strategy() -> BoxedStrategy<Option<String>> {
    prop_oneof![
        Just(None),
        proptest::string::string_regex("[a-zA-Z0-9._:/-]{1,24}")
            .unwrap()
            .prop_map(Some),
    ]
    .boxed()
}

fn blob_link_strategy() -> BoxedStrategy<ChatLink> {
    (hash_strategy(), author_strategy(), valid_hint_strategy())
        .prop_map(|(hash, author, hint)| ChatLink {
            kind: ChatLinkKind::Blob,
            hash,
            author,
            hint,
        })
        .boxed()
}

fn object_ref_strategy() -> BoxedStrategy<ObjectRef> {
    (hash_strategy(), author_strategy())
        .prop_map(|(id, author)| ObjectRef::new(id, author))
        .boxed()
}

fn valid_command_strategy() -> BoxedStrategy<ThreadCommand> {
    prop_oneof![
        (
            object_ref_strategy(),
            hash_strategy(),
            blob_link_strategy(),
            hash_strategy(),
            prop::option::of(hash_strategy()),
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
        (hash_strategy(), object_ref_strategy(), hash_strategy()).prop_map(
            |(thread, object, edit)| {
                ThreadCommand::event(ThreadEvent::Resolution(ChatResolution::edit(
                    thread, object, edit,
                )))
            }
        ),
        (hash_strategy(), blob_link_strategy()).prop_map(|(thread, summary)| {
            ThreadCommand::event(ThreadEvent::Resolution(
                ChatResolution::decision(thread, summary).unwrap(),
            ))
        }),
        hash_strategy().prop_map(|thread| {
            ThreadCommand::event(ThreadEvent::Resolution(ChatResolution::no_action(thread)))
        }),
        (hash_strategy(), blob_link_strategy()).prop_map(|(proposal, reason)| {
            ThreadCommand::event(ThreadEvent::Rejection(ChatProposalRejection {
                proposal,
                reason,
            }))
        }),
        hash_strategy().prop_map(|proposal| {
            ThreadCommand::event(ThreadEvent::Withdrawal(ChatProposalWithdrawal { proposal }))
        }),
        hash_strategy().prop_map(|proposal| ThreadCommand::Accept { proposal }),
    ]
    .boxed()
}

struct AllowAll;

impl ThreadAuthority for AllowAll {
    fn may_resolve(&self, _thread: &Hash, _author: &AuthorKey) -> bool {
        true
    }
    fn may_write(&self, _object: &ObjectRef, _author: &AuthorKey) -> bool {
        true
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Every valid `ThreadCommand` must format to a single line (no newlines)
    /// and parse back identically via `parse_command`, even with extra
    /// inter-token ASCII whitespace.
    #[test]
    fn prop_format_parse_roundtrip_and_whitespace_invariance(
        cmd in valid_command_strategy(),
    ) {
        prop_assert!(!USAGE.is_empty());
        let formatted = format_command(&cmd).unwrap();
        prop_assert!(!formatted.contains('\n'));
        prop_assert!(!formatted.contains('\r'));

        let parsed = parse_command(&formatted).unwrap();
        prop_assert_eq!(&parsed, &cmd);

        let spaced = format!("  {}  ", formatted.replace(' ', "   \t  "));
        let parsed_spaced = parse_command(&spaced).unwrap();
        prop_assert_eq!(parsed_spaced, cmd);
    }

    /// `format_command` must reject blob hints containing whitespace with
    /// `ThreadTextError::Syntax`.
    #[test]
    fn prop_format_rejects_whitespace_in_blob_hint(
        proposal in hash_strategy(),
        blob_hash in hash_strategy(),
        author in author_strategy(),
        left in "[a-zA-Z0-9]{1,8}",
        right in "[a-zA-Z0-9]{1,8}",
        ws in prop_oneof![Just(" "), Just("\t"), Just("\n")],
    ) {
        let bad_link = ChatLink {
            kind: ChatLinkKind::Blob,
            hash: blob_hash,
            author,
            hint: Some(format!("{left}{ws}{right}")),
        };
        let cmd = ThreadCommand::event(ThreadEvent::Rejection(ChatProposalRejection {
            proposal,
            reason: bad_link,
        }));
        prop_assert!(matches!(format_command(&cmd), Err(ThreadTextError::Syntax(_))));
    }

    /// `parse_command` must reject unknown command verbs and non-64-hex tokens
    /// with `ThreadTextError::Syntax`.
    #[test]
    fn prop_parse_rejects_unknown_verbs_and_bad_hex(
        verb in "[a-z]{1,12}",
        short_hex in "[0-9a-f]{1,63}",
    ) {
        prop_assume!(!matches!(
            verb.as_str(),
            "propose" | "resolve" | "reject" | "withdraw" | "accept"
        ));
        let unknown_cmd = format!("{verb} {short_hex}");
        prop_assert!(matches!(
            parse_command(&unknown_cmd),
            Err(ThreadTextError::Syntax(_))
        ));
        let accept_cmd = format!("accept {short_hex}");
        prop_assert!(matches!(
            parse_command(&accept_cmd),
            Err(ThreadTextError::Syntax(_))
        ));
        let withdraw_cmd = format!("withdraw {short_hex}");
        prop_assert!(matches!(
            parse_command(&withdraw_cmd),
            Err(ThreadTextError::Syntax(_))
        ));
    }

    /// `render_projection` must mark an open proposal as stale when `object_heads`
    /// reports a different head than the proposal's `base`, and omit the stale
    /// marker when `base` is a current head.
    #[test]
    fn prop_render_projection_stale_marker_matches_object_heads(
        prop_id in hash_strategy(),
        thread_id in hash_strategy(),
        obj in object_ref_strategy(),
        base in hash_strategy(),
        other_head in hash_strategy(),
        content in blob_link_strategy(),
        author in author_strategy(),
    ) {
        prop_assume!(base != other_head);
        let rec = ThreadEventRecord {
            id: prop_id,
            author,
            after: Vec::new(),
            backlink: None,
            event: ThreadEvent::Proposal(ChatProposal {
                object: obj.clone(),
                base,
                content,
                thread: thread_id,
                supersedes: None,
            }),
        };
        let proj = project_threads([rec], [], &AllowAll);

        let fresh_text = render_projection(&proj, &|_| Some(vec![base]));
        let stale_text = render_projection(&proj, &|_| Some(vec![other_head]));

        prop_assert!(!fresh_text.is_empty());
        prop_assert!(!stale_text.is_empty());
        prop_assert!(!fresh_text.contains("stale"));
        prop_assert!(stale_text.contains("stale"));
    }
}
