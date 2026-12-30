//! Pass-4 property-based audit tests for `id_store::thread_resolution` (Refs #7849).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::waiting::AuthorKey;
use id_store::chat::{ChatLink, ChatLinkKind};
use id_store::chat_anchor::ObjectRef;
use id_store::thread_resolution::{
    AcceptingEdit, BaseStanding, CHAT_PROPOSAL_KIND, CHAT_PROPOSAL_REJECTION_KIND,
    CHAT_PROPOSAL_WITHDRAWAL_KIND, CHAT_RESOLUTION_KIND, ChatProposal, ChatProposalRejection,
    ChatProposalWithdrawal, ChatResolution, ProposalState, ResolutionKind, ThreadAuthority,
    ThreadEvent, ThreadEventRecord, check_thread_event, is_thread_event_kind, project_threads,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn h(seed: u8) -> Hash {
    Hash::digest([seed])
}

fn author(seed: u8) -> AuthorKey {
    [seed; 32]
}

fn obj(seed: u8) -> ObjectRef {
    ObjectRef::new(h(100 + seed), author(100 + seed))
}

fn blob_link(seed: u8) -> ChatLink {
    ChatLink {
        kind: ChatLinkKind::Blob,
        hash: h(180 + seed),
        author: author(1),
        hint: None,
    }
}

struct ConfigurableAuthority {
    resolvers: Vec<AuthorKey>,
    writers: Vec<AuthorKey>,
}

impl ThreadAuthority for ConfigurableAuthority {
    fn may_resolve(&self, _thread: &Hash, author: &AuthorKey) -> bool {
        self.resolvers.contains(author)
    }

    fn may_write(&self, _object: &ObjectRef, author: &AuthorKey) -> bool {
        self.writers.contains(author)
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Permutation and duplicate-delivery invariance: shuffling and repeating events and
    /// accepting edits yields the exact same `ThreadProjection`.
    #[test]
    fn projection_is_permutation_and_duplicate_invariant(
        perm_seed in any::<u64>(),
        dup_mask in any::<u8>(),
    ) {
        let auth = ConfigurableAuthority {
            resolvers: vec![author(1), author(2)],
            writers: vec![author(2)],
        };
        let target_obj = obj(1);
        let thread = h(10);
        let base = h(11);

        let mut events = vec![
            ThreadEventRecord {
                id: h(20),
                author: author(1),
                after: vec![],
                backlink: None,
                event: ThreadEvent::Resolution(ChatResolution::no_action(thread)),
            },
            ThreadEventRecord {
                id: h(21),
                author: author(2),
                after: vec![h(20)],
                backlink: None,
                event: ThreadEvent::Resolution(ChatResolution::edit(thread, target_obj, h(30))),
            },
            ThreadEventRecord {
                id: h(22),
                author: author(1),
                after: vec![],
                backlink: None,
                event: ThreadEvent::Proposal(ChatProposal {
                    object: target_obj,
                    base,
                    content: blob_link(1),
                    thread,
                    supersedes: None,
                }),
            },
            ThreadEventRecord {
                id: h(23),
                author: author(2),
                after: vec![h(22)],
                backlink: None,
                event: ThreadEvent::Rejection(ChatProposalRejection {
                    proposal: h(22),
                    reason: blob_link(2),
                }),
            },
            // Unauthorized resolution from author(9) -> refused.
            ThreadEventRecord {
                id: h(24),
                author: author(9),
                after: vec![],
                backlink: None,
                event: ThreadEvent::Resolution(ChatResolution::no_action(thread)),
            },
        ];
        let mut edits = vec![AcceptingEdit {
            id: h(30),
            author: author(2),
            object: target_obj,
            proposal: h(22),
        }];

        let baseline = project_threads(events.clone(), edits.clone(), &auth);

        // Deterministically rotate/reverse and duplicate entries according to inputs.
        let rot = (perm_seed as usize) % events.len();
        events.rotate_left(rot);
        if perm_seed & 1 == 1 {
            events.reverse();
        }
        for i in 0..events.len() {
            if (dup_mask >> (i % 8)) & 1 == 1 {
                events.push(events[i].clone());
            }
        }
        if dup_mask & 1 == 1 {
            edits.push(edits[0].clone());
        }

        let permuted = project_threads(events, edits, &auth);
        prop_assert_eq!(permuted, baseline);
    }

    /// Proposal closing-event precedence lattice: Accepted > Rejected > Withdrawn > Superseded > Proposed.
    #[test]
    fn proposal_closing_precedence_lattice(
        has_accept in any::<bool>(),
        has_reject in any::<bool>(),
        has_withdraw in any::<bool>(),
        has_supersede in any::<bool>(),
        head_matches_base in any::<bool>(),
    ) {
        let proposer = author(1);
        let writer = author(2);
        let auth = ConfigurableAuthority {
            resolvers: vec![proposer, writer],
            writers: vec![writer],
        };
        let target_obj = obj(3);
        let thread = h(40);
        let base = h(41);

        let mut events = vec![ThreadEventRecord {
            id: h(50),
            author: proposer,
            after: vec![],
            backlink: None,
            event: ThreadEvent::Proposal(ChatProposal {
                object: target_obj,
                base,
                content: blob_link(3),
                thread,
                supersedes: None,
            }),
        }];

        if has_reject {
            events.push(ThreadEventRecord {
                id: h(51),
                author: writer,
                after: vec![h(50)],
                backlink: None,
                event: ThreadEvent::Rejection(ChatProposalRejection {
                    proposal: h(50),
                    reason: blob_link(4),
                }),
            });
        }
        if has_withdraw {
            events.push(ThreadEventRecord {
                id: h(52),
                author: proposer,
                after: vec![h(50)],
                backlink: None,
                event: ThreadEvent::Withdrawal(ChatProposalWithdrawal { proposal: h(50) }),
            });
        }
        if has_supersede {
            events.push(ThreadEventRecord {
                id: h(53),
                author: proposer,
                after: vec![h(50)],
                backlink: None,
                event: ThreadEvent::Proposal(ChatProposal {
                    object: target_obj,
                    base,
                    content: blob_link(5),
                    thread,
                    supersedes: Some(h(50)),
                }),
            });
        }

        let edits = if has_accept {
            vec![AcceptingEdit {
                id: h(60),
                author: writer,
                object: target_obj,
                proposal: h(50),
            }]
        } else {
            vec![]
        };

        let proj = project_threads(events, edits, &auth);
        let p50 = proj.proposals.iter().find(|p| p.id == h(50)).unwrap();

        let expected_state = if has_accept {
            ProposalState::Accepted
        } else if has_reject {
            ProposalState::Rejected
        } else if has_withdraw {
            ProposalState::Withdrawn
        } else if has_supersede {
            ProposalState::Superseded
        } else {
            ProposalState::Proposed
        };
        prop_assert_eq!(p50.state, expected_state);
        prop_assert_eq!(!p50.accepted_by.is_empty(), has_accept);
        prop_assert_eq!(!p50.rejected_by.is_empty(), has_reject);
        prop_assert_eq!(!p50.withdrawn_by.is_empty(), has_withdraw);
        prop_assert_eq!(!p50.superseded_by.is_empty(), has_supersede);

        let heads = if head_matches_base { vec![base] } else { vec![h(99)] };
        let reviews = proj.review(&target_obj, &heads);
        let r50 = reviews.iter().find(|r| r.record.id == h(50)).unwrap();
        let expected_standing = if expected_state != ProposalState::Proposed {
            BaseStanding::Closed
        } else if head_matches_base {
            BaseStanding::Current
        } else {
            BaseStanding::Stale { heads: vec![h(99)] }
        };
        prop_assert_eq!(&r50.base, &expected_standing);
    }

    /// `visible_to` never leaks unreadable threads, unreadable objects, refused IDs, or
    /// superseding proposals from hidden threads.
    #[test]
    fn visible_to_hides_unreadable_edges_and_refused(
        can_read_t1 in any::<bool>(),
        can_read_t2 in any::<bool>(),
        can_read_obj in any::<bool>(),
    ) {
        let proposer = author(1);
        let outsider = author(9);
        let auth = ConfigurableAuthority {
            resolvers: vec![proposer],
            writers: vec![proposer],
        };
        let target_obj = obj(5);
        let t1 = h(70);
        let t2 = h(71);
        let base = h(72);

        let events = vec![
            ThreadEventRecord {
                id: h(80),
                author: proposer,
                after: vec![],
                backlink: None,
                event: ThreadEvent::Proposal(ChatProposal {
                    object: target_obj,
                    base,
                    content: blob_link(6),
                    thread: t1,
                    supersedes: None,
                }),
            },
            ThreadEventRecord {
                id: h(81),
                author: proposer,
                after: vec![h(80)],
                backlink: None,
                event: ThreadEvent::Proposal(ChatProposal {
                    object: target_obj,
                    base,
                    content: blob_link(7),
                    thread: t2,
                    supersedes: Some(h(80)),
                }),
            },
            // Refused outsider withdrawal.
            ThreadEventRecord {
                id: h(82),
                author: outsider,
                after: vec![],
                backlink: None,
                event: ThreadEvent::Withdrawal(ChatProposalWithdrawal { proposal: h(80) }),
            },
        ];

        let proj = project_threads(events, vec![], &auth);
        prop_assert_eq!(&proj.refused, &vec![h(82)]);

        let view = proj.visible_to(
            &|th| (*th == t1 && can_read_t1) || (*th == t2 && can_read_t2),
            &|o| *o == target_obj && can_read_obj,
        );
        prop_assert!(view.refused.is_empty());

        if can_read_t1 && can_read_obj {
            let p80 = view.proposals.iter().find(|p| p.id == h(80)).unwrap();
            if can_read_t2 {
                prop_assert_eq!(p80.state, ProposalState::Superseded);
                prop_assert_eq!(&p80.superseded_by, &vec![h(81)]);
            } else {
                // Hidden superseder must not leak; state reverts to Proposed.
                prop_assert_eq!(p80.state, ProposalState::Proposed);
                prop_assert!(p80.superseded_by.is_empty());
            }
        } else {
            prop_assert!(view.proposals.iter().all(|p| p.id != h(80)));
        }
    }

    /// Kind tagging, `check_thread_event`, `is_thread_event_kind`, and JSON roundtrip invariants.
    #[test]
    fn event_kind_and_json_roundtrip(seed in 1u8..50u8) {
        let kinds = [
            CHAT_RESOLUTION_KIND,
            CHAT_PROPOSAL_KIND,
            CHAT_PROPOSAL_REJECTION_KIND,
            CHAT_PROPOSAL_WITHDRAWAL_KIND,
        ];
        for k in kinds {
            prop_assert!(is_thread_event_kind(k));
        }
        prop_assert!(!is_thread_event_kind("chat.message.v1"));

        let res_decision = ChatResolution::decision(h(seed), blob_link(seed)).unwrap();
        prop_assert_eq!(res_decision.kind, ResolutionKind::Decision);
        let ev = ThreadEvent::Resolution(res_decision);
        prop_assert!(check_thread_event(CHAT_RESOLUTION_KIND, &ev).is_ok());
        prop_assert!(check_thread_event(CHAT_PROPOSAL_KIND, &ev).is_err());

        let json = serde_json::to_string(&ev).unwrap();
        let decoded: ThreadEvent = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, ev);
    }
}
