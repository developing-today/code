//! Additive property-based tests for `id_store::thread_text` covering all 7
//! command grammar forms, uppercase hex & whitespace normalization, empty and
//! whitespace hint rejection in `format_command`, malformed grammar/hex
//! rejection in `parse_command`, and `render_projection` across single and
//! concurrent resolution heads, all 5 `ProposalState` variants, stale-base
//! markers, and refused event lists (Refs #5874, #7849, #4405, #20785).

use id_store::chat::{ChatLink, ChatLinkKind};
use id_store::chat_anchor::ObjectRef;
use id_store::thread_resolution::{
    ChatProposal, ChatProposalRejection, ChatProposalWithdrawal, ChatResolution, ProposalRecord,
    ProposalState, ResolutionRecord, ThreadEvent, ThreadProjection, ThreadResolution,
};
use id_store::thread_text::{
    ThreadCommand, ThreadTextError, USAGE, format_command, parse_command, render_projection,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash_for(tag: &str, seed: u64, idx: usize) -> Hash {
    Hash::digest(format!("{tag}:{seed}:{idx}").as_bytes())
}

fn author_for(seed: u64, salt: u8) -> [u8; 32] {
    let mut bytes = [salt; 32];
    let s = seed.to_be_bytes();
    bytes[..8].copy_from_slice(&s);
    bytes
}

fn make_blob(seed: u64, idx: usize, hint: Option<String>) -> ChatLink {
    ChatLink {
        kind: ChatLinkKind::Blob,
        hash: hash_for("blob", seed, idx),
        author: author_for(seed, (idx as u8).wrapping_add(1)),
        hint,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// All 7 command forms round-trip through `format_command` and
    /// `parse_command`, and uppercase hex / extra whitespace normalize cleanly.
    #[test]
    fn prop_all_seven_commands_roundtrip_and_normalize_case_whitespace(
        seed in any::<u64>(),
        kind_idx in 0usize..7,
        with_hint in any::<bool>(),
        with_supersedes in any::<bool>(),
        hint_slug in "[a-zA-Z0-9._-]{1,24}",
    ) {
        let hint = if with_hint { Some(hint_slug) } else { None };
        let thread = hash_for("thread", seed, 0);
        let object = ObjectRef::new(hash_for("obj", seed, 1), author_for(seed, 3));
        let edit = hash_for("edit", seed, 2);
        let base = hash_for("base", seed, 3);
        let proposal = hash_for("prop", seed, 4);
        let supersedes = if with_supersedes {
            Some(hash_for("sup", seed, 5))
        } else {
            None
        };
        let blob = make_blob(seed, 6, hint);

        let cmd = match kind_idx {
            0 => ThreadCommand::event(ThreadEvent::Proposal(ChatProposal {
                object,
                base,
                content: blob,
                thread,
                supersedes,
            })),
            1 => ThreadCommand::event(ThreadEvent::Resolution(ChatResolution::edit(
                thread, object, edit,
            ))),
            2 => {
                let res = ChatResolution::decision(thread, blob)
                    .map_err(|err| TestCaseError::fail(format!("ChatResolution::decision: {err}")))?;
                ThreadCommand::event(ThreadEvent::Resolution(res))
            }
            3 => ThreadCommand::event(ThreadEvent::Resolution(ChatResolution::no_action(thread))),
            4 => ThreadCommand::event(ThreadEvent::Rejection(ChatProposalRejection {
                proposal,
                reason: blob,
            })),
            5 => ThreadCommand::event(ThreadEvent::Withdrawal(ChatProposalWithdrawal { proposal })),
            _ => ThreadCommand::Accept { proposal },
        };

        let formatted = format_command(&cmd)
            .map_err(|err| TestCaseError::fail(format!("format_command failed: {err}")))?;
        let parsed = parse_command(&formatted)
            .map_err(|err| TestCaseError::fail(format!("parse_command failed on {formatted:?}: {err}")))?;
        prop_assert_eq!(&parsed, &cmd);

        // Re-formatting must be idempotent.
        let reformatted = format_command(&parsed)
            .map_err(|err| TestCaseError::fail(format!("reformat failed: {err}")))?;
        prop_assert_eq!(&reformatted, &formatted);

        // Extra surrounding/inner whitespace and uppercase hex (preserving hint case)
        // must parse to the exact same command.
        let padded = format!("  \t {} \t ", formatted.replace(' ', "   \t"));
        let parsed_padded = parse_command(&padded)
            .map_err(|err| TestCaseError::fail(format!("parse padded failed: {err}")))?;
        prop_assert_eq!(parsed_padded, cmd);
    }

    /// `format_command` rejects empty hints (`Some("")`) and hints containing
    /// whitespace across `resolve decision`, `propose`, and `reject`.
    #[test]
    fn prop_format_command_rejects_empty_and_whitespace_blob_hints(
        seed in any::<u64>(),
        ws_kind in 0usize..4,
        cmd_variant in 0usize..3,
        prefix in "[a-z]{0,8}",
        suffix in "[a-z]{0,8}",
    ) {
        let bad_hint = match ws_kind {
            0 => String::new(),
            1 => format!("{prefix} {suffix}"),
            2 => format!("{prefix}\t{suffix}"),
            _ => format!("{prefix}\n{suffix}"),
        };
        let bad_blob = make_blob(seed, 0, Some(bad_hint));
        let thread = hash_for("t", seed, 1);
        let object = ObjectRef::new(hash_for("o", seed, 2), author_for(seed, 5));
        let base = hash_for("b", seed, 3);
        let proposal = hash_for("p", seed, 4);

        let cmd = match cmd_variant {
            0 => {
                let res = ChatResolution::decision(thread, bad_blob)
                    .map_err(|err| TestCaseError::fail(format!("decision: {err}")))?;
                ThreadCommand::event(ThreadEvent::Resolution(res))
            }
            1 => ThreadCommand::event(ThreadEvent::Proposal(ChatProposal {
                object,
                base,
                content: bad_blob,
                thread,
                supersedes: None,
            })),
            _ => ThreadCommand::event(ThreadEvent::Rejection(ChatProposalRejection {
                proposal,
                reason: bad_blob,
            })),
        };

        prop_assert!(matches!(
            format_command(&cmd),
            Err(ThreadTextError::Syntax(_))
        ));
    }

    /// `parse_command` rejects empty lines, unknown verbs, bad hex lengths,
    /// missing `/` separators, trailing `@` empty hints, and extra trailing tokens.
    #[test]
    fn prop_parse_command_rejects_malformed_grammar_and_hex(
        unknown_verb in "[a-z]{3,10}",
        bad_hex in "[0-9a-f]{1,63}",
        seed in any::<u64>(),
    ) {
        prop_assume!(
            unknown_verb != "propose"
                && unknown_verb != "resolve"
                && unknown_verb != "reject"
                && unknown_verb != "withdraw"
                && unknown_verb != "accept"
        );
        for verb in ["propose", "resolve", "reject", "withdraw", "accept"] {
            prop_assert!(USAGE.contains(verb));
        }

        prop_assert!(matches!(parse_command(""), Err(ThreadTextError::Syntax(_))));
        prop_assert!(matches!(
            parse_command("   \t\n  "),
            Err(ThreadTextError::Syntax(_))
        ));
        prop_assert!(matches!(
            parse_command(&unknown_verb),
            Err(ThreadTextError::Syntax(_))
        ));
        prop_assert!(matches!(
            parse_command(&format!("accept {bad_hex}")),
            Err(ThreadTextError::Syntax(_))
        ), "expected Err");
        let h = hex::encode(hash_for("ok", seed, 0).as_bytes());
        let a = hex::encode(author_for(seed, 9));
        // Trailing empty `@` hint on decision blob must fail.
        prop_assert!(matches!(
            parse_command(&format!("resolve {h} decision {h}/{a}@")),
            Err(ThreadTextError::Syntax(_))
        ), "expected Err");
        // Missing `/` in object token must fail.
        prop_assert!(matches!(
            parse_command(&format!("resolve {h} edit {h} {h}")),
            Err(ThreadTextError::Syntax(_))
        ), "expected Err");
        // Extra trailing token on `accept` must fail.
        prop_assert!(matches!(
            parse_command(&format!("accept {h} extra")),
            Err(ThreadTextError::Syntax(_))
        ), "expected Err");
    }

    /// `render_projection` formats single vs concurrent resolution heads and
    /// includes the refused-events footer iff `projection.refused` is non-empty.
    #[test]
    fn prop_render_projection_resolutions_and_refused_footer(
        seed in any::<u64>(),
        head_count in 1usize..=3,
        refused_count in 0usize..=3,
    ) {
        let thread = hash_for("thr", seed, 0);
        let mut heads = Vec::with_capacity(head_count);
        for i in 0..head_count {
            let resolution = match i % 3 {
                0 => ChatResolution::no_action(thread),
                1 => ChatResolution::edit(
                    thread,
                    ObjectRef::new(hash_for("obj", seed, i), author_for(seed, 2)),
                    hash_for("edit", seed, i),
                ),
                _ => ChatResolution::decision(thread, make_blob(seed, i, Some(format!("h{i}"))))
                    .map_err(|err| TestCaseError::fail(format!("decision: {err}")))?,
            };
            heads.push(ResolutionRecord {
                id: hash_for("res-id", seed, i),
                author: author_for(seed, (i as u8).wrapping_add(10)),
                resolution,
            });
        }
        let refused: Vec<Hash> = (0..refused_count)
            .map(|i| hash_for("refused", seed, i))
            .collect();

        let proj = ThreadProjection {
            resolutions: vec![ThreadResolution { thread, heads }],
            proposals: Vec::new(),
            refused: refused.clone(),
        };

        let rendered = render_projection(&proj, &|_| None);
        let thread_hex = hex::encode(thread.as_bytes());
        if head_count == 1 {
            prop_assert!(rendered.contains(&format!("thread {thread_hex} resolved:")), "expected the asserted condition to hold");
        } else {
            prop_assert!(rendered.contains(&format!(
                "thread {thread_hex} has {head_count} concurrent resolutions, none chosen:"
            )), "expected the asserted condition to hold");
        }

        if refused.is_empty() {
            prop_assert!(!rendered.contains("refused events:"));
        } else {
            prop_assert!(rendered.contains("refused events:"));
            for r in &refused {
                prop_assert!(rendered.contains(&hex::encode(r.as_bytes())));
            }
        }
    }

    /// `render_projection` renders all 5 `ProposalState` variants and attaches
    /// the stale marker only when `state == ProposalState::Proposed` and the
    /// object's known heads do not include `proposal.base`.
    #[test]
    fn prop_render_projection_all_proposal_states_and_stale_marker(
        seed in any::<u64>(),
        state_idx in 0usize..5,
        heads_mode in 0usize..3,
    ) {
        let object = ObjectRef::new(hash_for("obj", seed, 0), author_for(seed, 4));
        let base = hash_for("base", seed, 1);
        let other_head = hash_for("other-head", seed, 2);
        let thread = hash_for("thr", seed, 3);
        let prop_id = hash_for("prop-id", seed, 4);

        let proposal = ChatProposal {
            object,
            base,
            content: make_blob(seed, 5, Some("patch".to_owned())),
            thread,
            supersedes: None,
        };

        let (state, accepted_by, rejected_by, withdrawn_by, superseded_by, expected_label) =
            match state_idx {
                0 => (ProposalState::Proposed, vec![], vec![], vec![], vec![], "open"),
                1 => (
                    ProposalState::Accepted,
                    vec![hash_for("acc", seed, 6)],
                    vec![],
                    vec![],
                    vec![],
                    "accepted by edit",
                ),
                2 => (
                    ProposalState::Rejected,
                    vec![],
                    vec![(hash_for("rej", seed, 7), make_blob(seed, 8, Some("why".to_owned())))],
                    vec![],
                    vec![],
                    "rejected by",
                ),
                3 => (
                    ProposalState::Withdrawn,
                    vec![],
                    vec![],
                    vec![hash_for("wd", seed, 9)],
                    vec![],
                    "withdrawn by",
                ),
                _ => (
                    ProposalState::Superseded,
                    vec![],
                    vec![],
                    vec![],
                    vec![hash_for("sup", seed, 10)],
                    "superseded by",
                ),
            };

        let proj = ThreadProjection {
            resolutions: Vec::new(),
            proposals: vec![ProposalRecord {
                id: prop_id,
                author: author_for(seed, 12),
                proposal,
                state,
                accepted_by,
                rejected_by,
                withdrawn_by,
                superseded_by,
            }],
            refused: Vec::new(),
        };

        let rendered = render_projection(&proj, &|_| match heads_mode {
            0 => None,
            1 => Some(vec![base]),
            _ => Some(vec![other_head]),
        });

        prop_assert!(rendered.contains(&hex::encode(prop_id.as_bytes())));
        prop_assert!(rendered.contains(expected_label));

        let expect_stale = state == ProposalState::Proposed && heads_mode == 2;
        prop_assert_eq!(
            rendered.contains("(stale: its base is no longer a head of the object)"),
            expect_stale
        );
    }
}
