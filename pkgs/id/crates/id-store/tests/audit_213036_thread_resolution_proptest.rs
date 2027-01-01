//! Property-based tests for `id_store::thread_resolution` (audit run 213036).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::waiting::AuthorKey;
use id_store::chat::{ChatLink, ChatLinkKind};
use id_store::chat_anchor::ObjectRef;
use id_store::thread_resolution::{
    AcceptingEdit, BaseStanding, CHAT_PROPOSAL_KIND, CHAT_PROPOSAL_REJECTION_KIND,
    CHAT_PROPOSAL_WITHDRAWAL_KIND, CHAT_RESOLUTION_KIND, ChatProposal, ChatProposalRejection,
    ChatProposalWithdrawal, ChatResolution, ProposalState, ResolutionKind, ThreadAuthority,
    ThreadEvent, ThreadEventError, ThreadEventRecord, check_thread_event, is_thread_event_kind,
    project_threads,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash(seed: u8) -> Hash {
    Hash::digest([seed])
}

fn author(seed: u8) -> AuthorKey {
    [seed; 32]
}

fn object(seed: u8) -> ObjectRef {
    ObjectRef::new(
        hash(100u8.wrapping_add(seed)),
        author(100u8.wrapping_add(seed)),
    )
}

fn blob_link(seed: u8) -> ChatLink {
    ChatLink {
        kind: ChatLinkKind::Blob,
        hash: hash(200u8.wrapping_add(seed)),
        author: author(1),
        hint: None,
    }
}

struct ScopedAuthority {
    resolvers: Vec<AuthorKey>,
    writers: Vec<AuthorKey>,
}

impl ThreadAuthority for ScopedAuthority {
    fn may_resolve(&self, _thread: &Hash, who: &AuthorKey) -> bool {
        self.resolvers.contains(who)
    }

    fn may_write(&self, _object: &ObjectRef, who: &AuthorKey) -> bool {
        self.writers.contains(who)
    }
}

proptest! {
    #[test]
    fn prop_event_kind_recognition_and_resolution_validation(
        other_kind in "[a-z.]{1,24}",
        thread_seed in 1u8..=8u8,
        obj_seed in 1u8..=8u8,
        edit_seed in 1u8..=8u8,
    ) {
        prop_assert!(is_thread_event_kind(CHAT_RESOLUTION_KIND));
        prop_assert!(is_thread_event_kind(CHAT_PROPOSAL_KIND));
        prop_assert!(is_thread_event_kind(CHAT_PROPOSAL_REJECTION_KIND));
        prop_assert!(is_thread_event_kind(CHAT_PROPOSAL_WITHDRAWAL_KIND));
        let is_known = matches!(
            other_kind.as_str(),
            CHAT_RESOLUTION_KIND
                | CHAT_PROPOSAL_KIND
                | CHAT_PROPOSAL_REJECTION_KIND
                | CHAT_PROPOSAL_WITHDRAWAL_KIND
        );
        prop_assert_eq!(is_thread_event_kind(&other_kind), is_known);

        let valid_edit = ChatResolution::edit(hash(thread_seed), object(obj_seed), hash(edit_seed));
        prop_assert_eq!(valid_edit.check(), Ok(()));
        let event = ThreadEvent::Resolution(valid_edit.clone());
        prop_assert_eq!(check_thread_event(CHAT_RESOLUTION_KIND, &event), Ok(()));
        prop_assert!(matches!(
            check_thread_event(CHAT_PROPOSAL_KIND, &event),
            Err(ThreadEventError::KindMismatch { .. })
        ), "expected the asserted condition to hold");

        let missing_edit = ChatResolution {
            thread: hash(thread_seed),
            kind: ResolutionKind::Edit,
            object: Some(object(obj_seed)),
            edit: None,
            summary: None,
        };
        prop_assert!(missing_edit.check().is_err());

        let decision_with_edit = ChatResolution {
            thread: hash(thread_seed),
            kind: ResolutionKind::Decision,
            object: Some(object(obj_seed)),
            edit: Some(hash(edit_seed)),
            summary: None,
        };
        prop_assert!(decision_with_edit.check().is_err());
    }

    #[test]
    fn prop_project_threads_permutation_and_duplicate_invariance(
        shuffle_seed in any::<u64>(),
        dup_mask in any::<u8>(),
    ) {
        let auth = ScopedAuthority {
            resolvers: vec![author(1), author(2)],
            writers: vec![author(2)],
        };
        let events = vec![
            ThreadEventRecord {
                id: hash(10),
                author: author(1),
                after: vec![],
                backlink: None,
                event: ThreadEvent::Resolution(ChatResolution::decision(hash(1), blob_link(1)).expect("valid decision")),
            },
            ThreadEventRecord {
                id: hash(11),
                author: author(2),
                after: vec![hash(10)],
                backlink: None,
                event: ThreadEvent::Resolution(ChatResolution::edit(hash(1), object(1), hash(50))),
            },
            ThreadEventRecord {
                id: hash(12),
                author: author(9), // unauthorized resolver -> refused
                after: vec![],
                backlink: None,
                event: ThreadEvent::Resolution(ChatResolution::no_action(hash(1))),
            },
            ThreadEventRecord {
                id: hash(20),
                author: author(1),
                after: vec![],
                backlink: None,
                event: ThreadEvent::Proposal(ChatProposal {
                    object: object(1),
                    base: hash(30),
                    content: blob_link(1),
                    thread: hash(1),
                    supersedes: None,
                }),
            },
            ThreadEventRecord {
                id: hash(21),
                author: author(1),
                after: vec![hash(20)],
                backlink: None,
                event: ThreadEvent::Proposal(ChatProposal {
                    object: object(1),
                    base: hash(30),
                    content: blob_link(2),
                    thread: hash(1),
                    supersedes: Some(hash(20)),
                }),
            },
            ThreadEventRecord {
                id: hash(22),
                author: author(2),
                after: vec![hash(21)],
                backlink: None,
                event: ThreadEvent::Rejection(ChatProposalRejection {
                    proposal: hash(21),
                    reason: blob_link(3),
                }),
            },
        ];
        let edits = vec![AcceptingEdit {
            id: hash(60),
            author: author(2),
            object: object(1),
            proposal: hash(20),
        }];

        let baseline = project_threads(events.clone(), edits.clone(), &auth);

        // Permute and selectively duplicate events/edits deterministically.
        let mut mutated_events = events.clone();
        let n = mutated_events.len();
        for i in 0..n {
            let j = usize::try_from((shuffle_seed.wrapping_add(i as u64 * 17)) % (n as u64))
                .unwrap_or(0);
            mutated_events.swap(i, j);
        }
        for (idx, ev) in events.iter().enumerate() {
            if (dup_mask & (1u8 << (idx % 8))) != 0 {
                mutated_events.push(ev.clone());
            }
        }
        let mut mutated_edits = edits;
        if (dup_mask & 1) != 0 {
            mutated_edits.push(AcceptingEdit {
                id: hash(60),
                author: author(2),
                object: object(1),
                proposal: hash(20),
            });
        }

        let replayed = project_threads(mutated_events, mutated_edits, &auth);
        prop_assert_eq!(replayed, baseline);
    }

    #[test]
    fn prop_proposal_lifecycle_precedence_and_authority_enforcement(
        has_accept in any::<bool>(),
        has_reject in any::<bool>(),
        has_withdraw in any::<bool>(),
        has_supersede in any::<bool>(),
    ) {
        let auth = ScopedAuthority {
            resolvers: vec![author(1), author(2)],
            writers: vec![author(2)],
        };
        let mut events = vec![
            ThreadEventRecord {
                id: hash(20),
                author: author(1),
                after: vec![],
                backlink: None,
                event: ThreadEvent::Proposal(ChatProposal {
                    object: object(1),
                    base: hash(30),
                    content: blob_link(1),
                    thread: hash(1),
                    supersedes: None,
                }),
            },
            // Unauthorized rejection (author 3 is not a writer) -> refused.
            ThreadEventRecord {
                id: hash(40),
                author: author(3),
                after: vec![hash(20)],
                backlink: None,
                event: ThreadEvent::Rejection(ChatProposalRejection {
                    proposal: hash(20),
                    reason: blob_link(4),
                }),
            },
            // Unauthorized withdrawal (author 2 is not proposer author 1) -> refused.
            ThreadEventRecord {
                id: hash(41),
                author: author(2),
                after: vec![hash(20)],
                backlink: None,
                event: ThreadEvent::Withdrawal(ChatProposalWithdrawal {
                    proposal: hash(20),
                }),
            },
        ];
        if has_reject {
            events.push(ThreadEventRecord {
                id: hash(22),
                author: author(2),
                after: vec![hash(20)],
                backlink: None,
                event: ThreadEvent::Rejection(ChatProposalRejection {
                    proposal: hash(20),
                    reason: blob_link(2),
                }),
            });
        }
        if has_withdraw {
            events.push(ThreadEventRecord {
                id: hash(23),
                author: author(1),
                after: vec![hash(20)],
                backlink: None,
                event: ThreadEvent::Withdrawal(ChatProposalWithdrawal {
                    proposal: hash(20),
                }),
            });
        }
        if has_supersede {
            events.push(ThreadEventRecord {
                id: hash(24),
                author: author(1),
                after: vec![hash(20)],
                backlink: None,
                event: ThreadEvent::Proposal(ChatProposal {
                    object: object(1),
                    base: hash(30),
                    content: blob_link(5),
                    thread: hash(1),
                    supersedes: Some(hash(20)),
                }),
            });
        }
        let edits = if has_accept {
            vec![AcceptingEdit {
                id: hash(60),
                author: author(2),
                object: object(1),
                proposal: hash(20),
            }]
        } else {
            vec![]
        };

        let proj = project_threads(events, edits, &auth);
        prop_assert!(proj.refused.contains(&hash(40)));
        prop_assert!(proj.refused.contains(&hash(41)));

        let Some(rec) = proj.proposals.iter().find(|p| p.id == hash(20)) else {
            return Err(TestCaseError::fail("target proposal missing from projection"));
        };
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
        prop_assert_eq!(rec.state, expected_state);
    }

    #[test]
    fn prop_visible_to_drops_unreadable_edges_and_clears_refused(
        can_see_thread1 in any::<bool>(),
        can_see_thread2 in any::<bool>(),
        can_see_obj1 in any::<bool>(),
    ) {
        let auth = ScopedAuthority {
            resolvers: vec![author(1)],
            writers: vec![author(1)],
        };
        let events = vec![
            // Proposal on thread 1
            ThreadEventRecord {
                id: hash(20),
                author: author(1),
                after: vec![],
                backlink: None,
                event: ThreadEvent::Proposal(ChatProposal {
                    object: object(1),
                    base: hash(30),
                    content: blob_link(1),
                    thread: hash(1),
                    supersedes: None,
                }),
            },
            // Superseding proposal on thread 2
            ThreadEventRecord {
                id: hash(21),
                author: author(1),
                after: vec![hash(20)],
                backlink: None,
                event: ThreadEvent::Proposal(ChatProposal {
                    object: object(1),
                    base: hash(30),
                    content: blob_link(2),
                    thread: hash(2),
                    supersedes: Some(hash(20)),
                }),
            },
            // Refused event (unauthorized author 9)
            ThreadEventRecord {
                id: hash(90),
                author: author(9),
                after: vec![],
                backlink: None,
                event: ThreadEvent::Resolution(ChatResolution::no_action(hash(1))),
            },
        ];

        let proj = project_threads(events, vec![], &auth);
        prop_assert!(proj.refused.contains(&hash(90)));

        let view = proj.visible_to(
            &|t| (*t == hash(1) && can_see_thread1) || (*t == hash(2) && can_see_thread2),
            &|o| *o == object(1) && can_see_obj1,
        );

        prop_assert!(view.refused.is_empty());
        if !can_see_obj1 {
            prop_assert!(view.proposals.is_empty());
        } else if can_see_thread1 && !can_see_thread2 {
            // Superseding proposal on unreadable thread 2 must not leak;
            // proposal 20 reverts to Proposed.
            prop_assert_eq!(view.proposals.len(), 1);
            prop_assert_eq!(view.proposals[0].id, hash(20));
            prop_assert!(view.proposals[0].superseded_by.is_empty());
            prop_assert_eq!(view.proposals[0].state, ProposalState::Proposed);
        } else if can_see_thread1 && can_see_thread2 {
            let Some(p20) = view.proposals.iter().find(|p| p.id == hash(20)) else {
                return Err(TestCaseError::fail("p20 missing when both threads readable"));
            };
            prop_assert_eq!(p20.state, ProposalState::Superseded);
            prop_assert_eq!(&p20.superseded_by, &vec![hash(21)]);
        }
    }

    #[test]
    fn prop_review_base_standing_reflects_heads_and_closed_state(
        base_seed in 1u8..=5u8,
        head_seeds in prop::collection::vec(1u8..=5u8, 0..5),
        close_proposal in any::<bool>(),
    ) {
        let auth = ScopedAuthority {
            resolvers: vec![author(1)],
            writers: vec![author(1)],
        };
        let events = vec![ThreadEventRecord {
            id: hash(20),
            author: author(1),
            after: vec![],
            backlink: None,
            event: ThreadEvent::Proposal(ChatProposal {
                object: object(1),
                base: hash(base_seed),
                content: blob_link(1),
                thread: hash(1),
                supersedes: None,
            }),
        }];
        let edits = if close_proposal {
            vec![AcceptingEdit {
                id: hash(60),
                author: author(1),
                object: object(1),
                proposal: hash(20),
            }]
        } else {
            vec![]
        };

        let proj = project_threads(events, edits, &auth);
        let heads: Vec<Hash> = head_seeds.iter().map(|s| hash(*s)).collect();
        let reviews = proj.review(&object(1), &heads);
        prop_assert_eq!(reviews.len(), 1);

        let mut expected_heads = heads;
        expected_heads.sort_by_key(|id| *id.as_bytes());
        expected_heads.dedup();

        if close_proposal {
            prop_assert_eq!(&reviews[0].base, &BaseStanding::Closed);
        } else if expected_heads.contains(&hash(base_seed)) {
            prop_assert_eq!(&reviews[0].base, &BaseStanding::Current);
        } else {
            prop_assert_eq!(
                &reviews[0].base,
                &BaseStanding::Stale {
                    heads: expected_heads,
                }
            );
        }
    }
}
