//! Property-based tests for `id_store::thread_text` terminal command grammar,
//! canonical formatting, boundary validation, and projection rendering.
//!
//! Refs #4405, #5885, #10255, #9115

use id_core::waiting::AuthorKey;
use id_store::chat::{ChatLink, ChatLinkKind, MAX_HINT_BYTES};
use id_store::chat_anchor::ObjectRef;
use id_store::thread_resolution::{
    AcceptingEdit, ChatProposal, ChatProposalRejection, ChatProposalWithdrawal, ChatResolution,
    ProposalState, ThreadAuthority, ThreadEvent, ThreadEventRecord, ThreadProjection,
    project_threads,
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

fn arb_blob() -> impl Strategy<Value = ChatLink> {
    (
        arb_hash(),
        arb_author(),
        proptest::option::of("[a-zA-Z0-9._:@/+=-]{1,64}"),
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
            let resolution = ChatResolution::decision(thread, summary)
                .unwrap_or_else(|_| ChatResolution::no_action(thread));
            ThreadCommand::event(ThreadEvent::Resolution(resolution))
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

fn hex_of(hash: &Hash) -> String {
    hex::encode(hash.as_bytes())
}

fn uppercase_hex_tokens_only(line: &str) -> String {
    line.split_whitespace()
        .map(|tok| {
            if let Some((pair, hint)) = tok.split_once('@') {
                format!("{}@{hint}", pair.to_ascii_uppercase())
            } else if tok.contains('/')
                || (tok.len() == 64 && tok.bytes().all(|b| b.is_ascii_hexdigit()))
            {
                tok.to_ascii_uppercase()
            } else {
                tok.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("  \t ")
}

#[derive(Debug)]
struct AllowAll;

impl ThreadAuthority for AllowAll {
    fn may_resolve(&self, _thread: &Hash, _author: &AuthorKey) -> bool {
        true
    }
    fn may_write(&self, _object: &ObjectRef, _author: &AuthorKey) -> bool {
        true
    }
}

#[derive(Debug)]
struct DenyThread {
    denied: Hash,
}

impl ThreadAuthority for DenyThread {
    fn may_resolve(&self, thread: &Hash, _author: &AuthorKey) -> bool {
        *thread != self.denied
    }
    fn may_write(&self, _object: &ObjectRef, _author: &AuthorKey) -> bool {
        true
    }
}

#[test]
fn usage_lists_all_seven_command_forms() {
    let lines: Vec<&str> = USAGE.lines().collect();
    assert_eq!(lines.len(), 7);
    assert!(lines.iter().any(|l| l.starts_with("propose ")));
    assert!(lines.iter().any(|l| l.contains(" edit ")));
    assert!(lines.iter().any(|l| l.contains(" decision ")));
    assert!(lines.iter().any(|l| l.contains(" no-action")));
    assert!(lines.iter().any(|l| l.starts_with("reject ")));
    assert!(lines.iter().any(|l| l.starts_with("withdraw ")));
    assert!(lines.iter().any(|l| l.starts_with("accept ")));
}

#[test]
fn non_nfc_hint_is_rejected_while_nfc_round_trips() {
    let thread = Hash::digest([1]);
    let hash = Hash::digest([2]);
    let author = [3u8; 32];
    let nfd_hint = "cafe\u{0301}".to_owned();
    let nfc_hint = "caf\u{00E9}".to_owned();

    let nfd_line = format!(
        "resolve {} decision {}/{}@{nfd_hint}",
        hex_of(&thread),
        hex_of(&hash),
        hex::encode(author)
    );
    assert!(matches!(
        parse_command(&nfd_line),
        Err(ThreadTextError::Event(_))
    ));

    let nfd_cmd = ThreadCommand::event(ThreadEvent::Rejection(ChatProposalRejection {
        proposal: thread,
        reason: ChatLink {
            kind: ChatLinkKind::Blob,
            hash,
            author,
            hint: Some(nfd_hint),
        },
    }));
    assert!(matches!(
        format_command(&nfd_cmd),
        Err(ThreadTextError::Event(_))
    ));

    let nfc_cmd = ThreadCommand::event(ThreadEvent::Rejection(ChatProposalRejection {
        proposal: thread,
        reason: ChatLink {
            kind: ChatLinkKind::Blob,
            hash,
            author,
            hint: Some(nfc_hint),
        },
    }));
    let formatted = format_command(&nfc_cmd);
    assert!(formatted.is_ok());
    if let Ok(line) = formatted {
        assert_eq!(parse_command(&line), Ok(nfc_cmd));
    }
}

#[test]
fn empty_projection_renders_empty_string() {
    let empty = ThreadProjection::default();
    let rendered = render_projection(&empty, &|_| None);
    assert!(rendered.is_empty());
}

proptest! {
    #[test]
    fn prop_format_parse_round_trip_and_canonical_idempotence(command in arb_command()) {
        let formatted = format_command(&command);
        prop_assert!(formatted.is_ok(), "valid command failed format_command: {formatted:?}");
        if let Ok(line) = formatted {
            prop_assert!(!line.contains('\n'));
            prop_assert!(!line.contains('\r'));
            let parsed = parse_command(&line);
            prop_assert_eq!(parsed, Ok(command.clone()));
            let reformatted = format_command(&command);
            prop_assert_eq!(reformatted, Ok(line));
        }
    }

    #[test]
    fn prop_case_insensitive_hex_and_whitespace_normalize_canonically(command in arb_command()) {
        if let Ok(canonical) = format_command(&command) {
            let noisy = format!(" \t {} \n ", uppercase_hex_tokens_only(&canonical));
            let parsed = parse_command(&noisy);
            prop_assert_eq!(parsed.as_ref(), Ok(&command));
            if let Ok(round_tripped) = parsed {
                prop_assert_eq!(format_command(&round_tripped), Ok(canonical));
            }
        }
    }

    #[test]
    fn prop_hint_length_boundaries_and_embedded_at_signs(
        proposal in arb_hash(),
        blob_hash in arb_hash(),
        author in arb_author(),
        valid_len in 1usize..=MAX_HINT_BYTES,
        extra in 1usize..=32usize,
        use_at_sign in any::<bool>(),
    ) {
        let mut valid_hint = "a".repeat(valid_len);
        if use_at_sign && valid_len >= 3 {
            valid_hint.replace_range(1..2, "@");
        }
        let valid_cmd = ThreadCommand::event(ThreadEvent::Rejection(ChatProposalRejection {
            proposal,
            reason: ChatLink {
                kind: ChatLinkKind::Blob,
                hash: blob_hash,
                author,
                hint: Some(valid_hint),
            },
        }));
        let formatted = format_command(&valid_cmd);
        prop_assert!(formatted.is_ok());
        if let Ok(line) = formatted {
            prop_assert_eq!(parse_command(&line), Ok(valid_cmd));
        }

        let oversized_hint = "b".repeat(MAX_HINT_BYTES + extra);
        let oversized_cmd = ThreadCommand::event(ThreadEvent::Rejection(ChatProposalRejection {
            proposal,
            reason: ChatLink {
                kind: ChatLinkKind::Blob,
                hash: blob_hash,
                author,
                hint: Some(oversized_hint.clone()),
            },
        }));
        prop_assert!(matches!(
            format_command(&oversized_cmd),
            Err(ThreadTextError::Event(_))
        ));

        let oversized_line = format!(
            "reject {} because {}/{}@{oversized_hint}",
            hex_of(&proposal),
            hex_of(&blob_hash),
            hex::encode(author)
        );
        prop_assert!(matches!(
            parse_command(&oversized_line),
            Err(ThreadTextError::Event(_))
        ));

        let empty_hint_cmd = ThreadCommand::event(ThreadEvent::Rejection(ChatProposalRejection {
            proposal,
            reason: ChatLink {
                kind: ChatLinkKind::Blob,
                hash: blob_hash,
                author,
                hint: Some(String::new()),
            },
        }));
        prop_assert!(matches!(
            format_command(&empty_hint_cmd),
            Err(ThreadTextError::Syntax(_))
        ));

        let empty_hint_line = format!(
            "reject {} because {}/{}@",
            hex_of(&proposal),
            hex_of(&blob_hash),
            hex::encode(author)
        );
        prop_assert!(matches!(
            parse_command(&empty_hint_line),
            Err(ThreadTextError::Syntax(_))
        ));
    }

    #[test]
    fn prop_whitespace_in_hint_rejected_by_format_command(
        id in arb_hash(),
        blob_hash in arb_hash(),
        author in arb_author(),
        ws in prop_oneof![Just(" "), Just("\t"), Just("\n"), Just("\r"), Just("\u{00A0}")],
    ) {
        let hint = format!("left{ws}right");
        let link = ChatLink {
            kind: ChatLinkKind::Blob,
            hash: blob_hash,
            author,
            hint: Some(hint),
        };
        let reject_cmd = ThreadCommand::event(ThreadEvent::Rejection(ChatProposalRejection {
            proposal: id,
            reason: link.clone(),
        }));
        prop_assert!(matches!(
            format_command(&reject_cmd),
            Err(ThreadTextError::Syntax(_))
        ));

        if let Ok(res) = ChatResolution::decision(id, link) {
            let decision_cmd = ThreadCommand::event(ThreadEvent::Resolution(res));
            prop_assert!(matches!(
                format_command(&decision_cmd),
                Err(ThreadTextError::Syntax(_))
            ));
        }
    }

    #[test]
    fn prop_bad_hex_tokens_return_syntax_error(
        bad_len in prop_oneof![0usize..64usize, 65usize..96usize],
        non_hex_pos in 0usize..64usize,
    ) {
        let wrong_len = "a".repeat(bad_len);
        let withdraw_wrong_len = format!("withdraw {wrong_len}");
        prop_assert!(matches!(
            parse_command(&withdraw_wrong_len),
            Err(ThreadTextError::Syntax(_))
        ));

        let accept_wrong_len = format!("accept {wrong_len}");
        prop_assert!(matches!(
            parse_command(&accept_wrong_len),
            Err(ThreadTextError::Syntax(_))
        ));

        let mut non_hex = "a".repeat(64);
        non_hex.replace_range(non_hex_pos..non_hex_pos + 1, "g");
        let resolve_non_hex = format!("resolve {non_hex} no-action");
        prop_assert!(matches!(
            parse_command(&resolve_non_hex),
            Err(ThreadTextError::Syntax(_))
        ));
    }

    #[test]
    fn prop_arbitrary_utf8_never_panics(line in ".*") {
        let _ = parse_command(&line);
    }

    #[test]
    fn prop_render_projection_arrival_order_invariance_and_staleness(
        hash_seeds in any::<[[u8; 32]; 12]>(),
        obj in arb_object(),
        proposer in arb_author(),
        resolver in arb_author(),
        content in arb_blob(),
    ) {
        let thread_ok = Hash::from_bytes(hash_seeds[0]);
        let thread_denied = Hash::from_bytes(hash_seeds[1]);
        let base_open = Hash::from_bytes(hash_seeds[2]);
        let base_closed = Hash::from_bytes(hash_seeds[3]);
        let other_head = Hash::from_bytes(hash_seeds[4]);
        let prop_open_id = Hash::from_bytes(hash_seeds[5]);
        let prop_acc_id = Hash::from_bytes(hash_seeds[6]);
        let prop_wd_id = Hash::from_bytes(hash_seeds[7]);
        let wd_ev_id = Hash::from_bytes(hash_seeds[8]);
        let res_ev_1 = Hash::from_bytes(hash_seeds[9]);
        let res_ev_2 = Hash::from_bytes(hash_seeds[10]);
        let denied_res_ev = Hash::from_bytes(hash_seeds[11]);
        let edit_id = Hash::digest(hash_seeds[6]);

        prop_assume!(thread_ok != thread_denied);
        prop_assume!(base_open != other_head);
        prop_assume!(
            prop_open_id != prop_acc_id
                && prop_open_id != prop_wd_id
                && prop_acc_id != prop_wd_id
        );
        prop_assume!(res_ev_1 != res_ev_2);

        let events = vec![
            ThreadEventRecord {
                id: prop_open_id,
                author: proposer,
                after: Vec::new(),
                backlink: None,
                event: ThreadEvent::Proposal(ChatProposal {
                    object: obj.clone(),
                    base: base_open,
                    content: content.clone(),
                    thread: thread_ok,
                    supersedes: None,
                }),
            },
            ThreadEventRecord {
                id: prop_acc_id,
                author: proposer,
                after: Vec::new(),
                backlink: None,
                event: ThreadEvent::Proposal(ChatProposal {
                    object: obj.clone(),
                    base: base_closed,
                    content: content.clone(),
                    thread: thread_ok,
                    supersedes: None,
                }),
            },
            ThreadEventRecord {
                id: prop_wd_id,
                author: proposer,
                after: Vec::new(),
                backlink: None,
                event: ThreadEvent::Proposal(ChatProposal {
                    object: obj.clone(),
                    base: base_open,
                    content,
                    thread: thread_ok,
                    supersedes: None,
                }),
            },
            ThreadEventRecord {
                id: wd_ev_id,
                author: proposer,
                after: Vec::new(),
                backlink: None,
                event: ThreadEvent::Withdrawal(ChatProposalWithdrawal {
                    proposal: prop_wd_id,
                }),
            },
            ThreadEventRecord {
                id: res_ev_1,
                author: resolver,
                after: Vec::new(),
                backlink: None,
                event: ThreadEvent::Resolution(ChatResolution::no_action(thread_ok)),
            },
            ThreadEventRecord {
                id: res_ev_2,
                author: resolver,
                after: Vec::new(),
                backlink: None,
                event: ThreadEvent::Resolution(ChatResolution::edit(
                    thread_ok,
                    obj.clone(),
                    edit_id,
                )),
            },
            ThreadEventRecord {
                id: denied_res_ev,
                author: resolver,
                after: Vec::new(),
                backlink: None,
                event: ThreadEvent::Resolution(ChatResolution::no_action(thread_denied)),
            },
        ];

        let edits = vec![AcceptingEdit {
            id: edit_id,
            author: resolver,
            object: obj,
            proposal: prop_acc_id,
        }];

        let mut reversed = events.clone();
        reversed.reverse();

        let authority = DenyThread {
            denied: thread_denied,
        };
        let proj_fwd = project_threads(events, edits.clone(), &authority);
        let proj_rev = project_threads(reversed, edits, &authority);

        let heads = vec![other_head];
        let text_fwd = render_projection(&proj_fwd, &|_| Some(heads.clone()));
        let text_rev = render_projection(&proj_rev, &|_| Some(heads.clone()));
        prop_assert_eq!(&text_fwd, &text_rev);

        prop_assert!(text_fwd.contains("has 2 concurrent resolutions, none chosen:"));
        prop_assert!(text_fwd.contains("refused events:"));
        prop_assert!(text_fwd.contains(&hex_of(&denied_res_ev)));
        prop_assert!(text_fwd.contains("withdrawn by"));
        prop_assert!(text_fwd.contains("accepted by edit"));
        prop_assert!(text_fwd.contains("(stale: its base is no longer a head of the object)"));

        let text_no_heads = render_projection(&proj_fwd, &|_| None);
        prop_assert!(!text_no_heads.contains("(stale:"));

        for rec in &proj_fwd.proposals {
            if rec.state != ProposalState::Proposed {
                let prefix = format!("proposal {}", hex_of(&rec.id));
                if let Some(line) = text_fwd.lines().find(|l| l.starts_with(&prefix)) {
                    prop_assert!(!line.contains("(stale:"));
                }
            }
        }
    }

    #[test]
    fn prop_visible_to_prevents_hidden_thread_and_object_leaks(
        visible_thread in arb_hash(),
        hidden_thread in arb_hash(),
        obj_visible in arb_object(),
        obj_hidden in arb_object(),
        base in arb_hash(),
        ev_vis in arb_hash(),
        ev_hid in arb_hash(),
        proposer in arb_author(),
        content in arb_blob(),
    ) {
        prop_assume!(visible_thread != hidden_thread);
        prop_assume!(obj_visible.object_id != obj_hidden.object_id);
        prop_assume!(ev_vis != ev_hid);

        let events = vec![
            ThreadEventRecord {
                id: ev_vis,
                author: proposer,
                after: Vec::new(),
                backlink: None,
                event: ThreadEvent::Proposal(ChatProposal {
                    object: obj_visible,
                    base,
                    content: content.clone(),
                    thread: visible_thread,
                    supersedes: None,
                }),
            },
            ThreadEventRecord {
                id: ev_hid,
                author: proposer,
                after: Vec::new(),
                backlink: None,
                event: ThreadEvent::Proposal(ChatProposal {
                    object: obj_hidden.clone(),
                    base,
                    content,
                    thread: hidden_thread,
                    supersedes: None,
                }),
            },
        ];

        let proj = project_threads(events, Vec::new(), &AllowAll);
        let filtered = proj.visible_to(
            &|thread| *thread != hidden_thread,
            &|obj| *obj != obj_hidden,
        );
        let text = render_projection(&filtered, &|_| None);

        prop_assert!(text.contains(&hex_of(&visible_thread)));
        prop_assert!(!text.contains(&hex_of(&hidden_thread)));
        prop_assert!(!text.contains(&hex_of(&obj_hidden.object_id)));
    }
}
