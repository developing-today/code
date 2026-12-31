//! Pass-4 property-based tests for `thread_text` command grammar round-trips,
//! whitespace normalization, and fail-closed syntax/hint validation
//! (Refs #7849).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use id_core::waiting::AuthorKey;
use id_store::chat::{ChatLink, ChatLinkKind};
use id_store::chat_anchor::ObjectRef;
use id_store::thread_resolution::{
    ChatProposal, ChatProposalRejection, ChatProposalWithdrawal, ChatResolution, ThreadEvent,
};
use id_store::thread_text::{
    ThreadCommand, ThreadTextError, USAGE, format_command, parse_command,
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
    proptest::option::of(
        proptest::string::string_regex("[a-zA-Z0-9._:/-]{1,24}")
            .map(Strategy::boxed)
            .unwrap_or_else(|_| Just("note.md".to_owned()).boxed()),
    )
    .boxed()
}

fn object_ref_strategy() -> BoxedStrategy<ObjectRef> {
    (hash_strategy(), author_strategy())
        .prop_map(|(id, author)| ObjectRef::new(id, author))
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

fn command_strategy() -> BoxedStrategy<ThreadCommand> {
    prop_oneof![
        (
            object_ref_strategy(),
            hash_strategy(),
            blob_link_strategy(),
            hash_strategy(),
            proptest::option::of(hash_strategy()),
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
                ChatResolution::decision(thread, summary).expect("blob link is valid decision"),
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Every valid `ThreadCommand` variant must round-trip losslessly through
    /// `format_command` -> `parse_command`, including under arbitrary extra
    /// ASCII whitespace between tokens.
    #[test]
    fn prop_command_format_parse_roundtrip_all_variants(
        cmd in command_strategy(),
        pad_spaces in 1usize..=4usize,
    ) {
        prop_assert!(!USAGE.is_empty());
        let formatted = format_command(&cmd).expect("valid command must format");
        let parsed = parse_command(&formatted).expect("formatted command must parse");
        prop_assert_eq!(&parsed, &cmd);

        // Re-formatting the parsed command is idempotent.
        let reformatted = format_command(&parsed).expect("reformat must succeed");
        prop_assert_eq!(&reformatted, &formatted);

        // Extra leading/trailing/inter-token whitespace must parse identically.
        let sep = " ".repeat(pad_spaces);
        let padded = format!(
            "\t{}{}\t",
            sep,
            formatted.split_whitespace().collect::<Vec<_>>().join(&sep)
        );
        let parsed_padded = parse_command(&padded).expect("padded command must parse");
        prop_assert_eq!(parsed_padded, cmd);
    }

    /// Malformed grammar lines, bad hex tokens, empty `@` hints, and
    /// whitespace-bearing `ChatLink` hints must fail closed with
    /// `ThreadTextError::Syntax`.
    #[test]
    fn prop_invalid_syntax_and_whitespace_hints_fail_closed(
        unknown_verb in "[a-z]{1,8}"
            .prop_filter("must not be a valid verb", |s| {
                !matches!(s.as_str(), "propose" | "resolve" | "reject" | "withdraw" | "accept")
            }),
        bad_hex in "[0-9a-f]{1,63}",
        hash in hash_strategy(),
        author in author_strategy(),
        prefix in "[a-z]{1,6}",
        suffix in "[a-z]{1,6}",
    ) {
        // Empty/whitespace lines fail closed.
        prop_assert!(matches!(parse_command(""), Err(ThreadTextError::Syntax(_))));
        prop_assert!(matches!(parse_command("   \t  "), Err(ThreadTextError::Syntax(_))));

        // Unknown command verb fails closed.
        prop_assert!(matches!(
            parse_command(&unknown_verb),
            Err(ThreadTextError::Syntax(_))
        ));

        // Short hex token fails closed on accept/withdraw.
        let bad_accept = format!("accept {bad_hex}");
        prop_assert!(matches!(
            parse_command(&bad_accept),
            Err(ThreadTextError::Syntax(_))
        ));
        let bad_withdraw = format!("withdraw {bad_hex}");
        prop_assert!(matches!(
            parse_command(&bad_withdraw),
            Err(ThreadTextError::Syntax(_))
        ));

        // Trailing `@` with empty hint fails closed.
        let h_hex = hex::encode(hash.as_bytes());
        let a_hex = hex::encode(author);
        let empty_hint_line = format!("resolve {h_hex} decision {h_hex}/{a_hex}@");
        prop_assert!(matches!(
            parse_command(&empty_hint_line),
            Err(ThreadTextError::Syntax(_))
        ));

        // `format_command` refuses empty or whitespace-containing blob hints.
        let ws_link = ChatLink {
            kind: ChatLinkKind::Blob,
            hash,
            author,
            hint: Some(format!("{prefix} {suffix}")),
        };
        let ws_cmd = ThreadCommand::event(ThreadEvent::Rejection(ChatProposalRejection {
            proposal: hash,
            reason: ws_link,
        }));
        prop_assert!(matches!(
            format_command(&ws_cmd),
            Err(ThreadTextError::Syntax(_))
        ));

        let empty_hint_link = ChatLink {
            kind: ChatLinkKind::Blob,
            hash,
            author,
            hint: Some(String::new()),
        };
        let empty_cmd = ThreadCommand::event(ThreadEvent::Rejection(ChatProposalRejection {
            proposal: hash,
            reason: empty_hint_link,
        }));
        prop_assert!(matches!(
            format_command(&empty_cmd),
            Err(ThreadTextError::Syntax(_))
        ));
    }
}
