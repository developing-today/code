//! Pass 6 property-based tests for `id_store::thread_resolution` (Refs #7849, Refs #4405).
//!
//! Validates thread resolution field checks, `project_threads` permutation and
//! duplicate-delivery idempotence, proposal lifecycle precedence, visibility
//! isolation (`visible_to`), and editor base-standing classification (`review`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::waiting::AuthorKey;
use id_store::chat::{ChatLink, ChatLinkKind};
use id_store::chat_anchor::ObjectRef;
use id_store::thread_resolution::{
    AcceptingEdit, BaseStanding, CHAT_PROPOSAL_KIND, CHAT_PROPOSAL_REJECTION_KIND,
    CHAT_PROPOSAL_WITHDRAWAL_KIND, CHAT_RESOLUTION_KIND, ChatProposal, ChatProposalRejection,
    ChatProposalWithdrawal, ChatResolution, ProposalState, ThreadAuthority, ThreadEvent,
    ThreadEventError, ThreadEventRecord, check_thread_event, is_thread_event_kind, project_threads,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn h(seed: u8) -> Hash {
    Hash::digest([seed])
}

fn key(seed: u8) -> AuthorKey {
    [seed; 32]
}

fn obj(seed: u8) -> ObjectRef {
    ObjectRef::new(h(100_u8.wrapping_add(seed)), key(100_u8.wrapping_add(seed)))
}

fn blob_link(seed: u8) -> ChatLink {
    ChatLink {
        kind: ChatLinkKind::Blob,
        hash: h(200_u8.wrapping_add(seed)),
        author: key(1),
        hint: None,
    }
}

struct Policy {
    deny_resolve: Vec<AuthorKey>,
    deny_write: Vec<AuthorKey>,
}

impl ThreadAuthority for Policy {
    fn may_resolve(&self, _thread: &Hash, author: &AuthorKey) -> bool {
        !self.deny_resolve.contains(author)
    }

    fn may_write(&self, _object: &ObjectRef, author: &AuthorKey) -> bool {
        !self.deny_write.contains(author)
    }
}

fn allow_all() -> Policy {
    Policy {
        deny_resolve: Vec::new(),
        deny_write: Vec::new(),
    }
}

proptest! {
    #[test]
    fn resolution_constructors_and_kind_check_enforce_invariants(
        thread_seed in any::<u8>(),
        obj_seed in any::<u8>(),
        edit_seed in any::<u8>(),
        blob_seed in any::<u8>(),
    ) {
        let edit_res = ChatResolution::edit(h(thread_seed), obj(obj_seed), h(edit_seed));
        prop_assert!(edit_res.check().is_ok());

        let no_action = ChatResolution::no_action(h(thread_seed));
        prop_assert!(no_action.check().is_ok());

        let decision = ChatResolution::decision(h(thread_seed), blob_link(blob_seed));
        prop_assert!(decision.is_ok());

        let ev = ThreadEvent::Resolution(no_action);
        prop_assert!(is_thread_event_kind(ev.kind()));
        prop_assert!(check_thread_event(CHAT_RESOLUTION_KIND, &ev).is_ok());
        let kind_mismatch = matches!(
            check_thread_event(CHAT_PROPOSAL_KIND, &ev),
            Err(ThreadEventError::KindMismatch { .. })
        );
        prop_assert!(kind_mismatch);
        prop_assert!(is_thread_event_kind(CHAT_PROPOSAL_REJECTION_KIND));
        prop_assert!(is_thread_event_kind(CHAT_PROPOSAL_WITHDRAWAL_KIND));
        prop_assert!(!is_thread_event_kind("chat.message.v1"));
    }

    #[test]
    fn project_threads_is_order_independent_and_duplicate_idempotent(
        // Distinct ids: duplicate *delivery* (below) replays identical
        // records, whereas two different events sharing one id are a
        // conflicting-id input whose first delivery wins by design.
        ids in prop::collection::btree_set(1_u8..=40, 1..12),
        authors in prop::collection::vec(1_u8..=4, 1..12),
    ) {
        let thread = h(1);
        let target_obj = obj(1);
        let base = h(2);

        let mut events = Vec::new();
        let mut edits = Vec::new();
        let mut first_proposal: Option<Hash> = None;

        for (idx, (&id_seed, &who_seed)) in ids.iter().zip(authors.iter()).enumerate() {
            let ev_id = h(id_seed);
            let event = match idx % 4 {
                0 => {
                    if first_proposal.is_none() {
                        first_proposal = Some(ev_id);
                    }
                    ThreadEvent::Proposal(ChatProposal {
                        object: target_obj.clone(),
                        base,
                        content: blob_link(id_seed),
                        thread,
                        supersedes: None,
                    })
                }
                1 => ThreadEvent::Resolution(ChatResolution::no_action(thread)),
                2 => ThreadEvent::Rejection(ChatProposalRejection {
                    proposal: first_proposal.unwrap_or(h(250)),
                    reason: blob_link(id_seed),
                }),
                _ => ThreadEvent::Withdrawal(ChatProposalWithdrawal {
                    proposal: first_proposal.unwrap_or(h(250)),
                }),
            };
            events.push(ThreadEventRecord {
                id: ev_id,
                author: key(who_seed),
                after: Vec::new(),
                backlink: None,
                event,
            });
        }

        if let Some(prop_id) = first_proposal {
            edits.push(AcceptingEdit {
                id: h(99),
                author: key(1),
                object: target_obj.clone(),
                proposal: prop_id,
            });
        }

        let policy = allow_all();
        let forward = project_threads(events.clone(), edits.clone(), &policy);

        let mut reversed_events = events.clone();
        reversed_events.reverse();
        let mut reversed_edits = edits.clone();
        reversed_edits.reverse();
        let backward = project_threads(reversed_events, reversed_edits, &policy);

        let mut dup_events = events.clone();
        dup_events.extend(events);
        let mut dup_edits = edits.clone();
        dup_edits.extend(edits);
        let duplicated = project_threads(dup_events, dup_edits, &policy);

        prop_assert_eq!(&forward, &backward);
        prop_assert_eq!(&forward, &duplicated);

        for pair in forward.proposals.windows(2) {
            prop_assert!(pair[0].id.as_bytes() < pair[1].id.as_bytes());
        }
        for pair in forward.refused.windows(2) {
            prop_assert!(pair[0].as_bytes() < pair[1].as_bytes());
        }
    }

    #[test]
    fn proposal_precedence_and_visibility_hiding_hold(
        include_accept in any::<bool>(),
        include_reject in any::<bool>(),
        include_withdraw in any::<bool>(),
        include_supersede in any::<bool>(),
        can_read_superseding_thread in any::<bool>(),
    ) {
        let t_main = h(10);
        let t_secret = h(11);
        let target_obj = obj(5);
        let base = h(12);
        let proposer = key(2);
        let writer = key(3);

        let p1_id = h(20);
        let p2_id = h(21);
        let mut events = vec![ThreadEventRecord {
            id: p1_id,
            author: proposer,
            after: Vec::new(),
            backlink: None,
            event: ThreadEvent::Proposal(ChatProposal {
                object: target_obj.clone(),
                base,
                content: blob_link(1),
                thread: t_main,
                supersedes: None,
            }),
        }];

        if include_reject {
            events.push(ThreadEventRecord {
                id: h(22),
                author: writer,
                after: Vec::new(),
                backlink: None,
                event: ThreadEvent::Rejection(ChatProposalRejection {
                    proposal: p1_id,
                    reason: blob_link(2),
                }),
            });
        }
        if include_withdraw {
            events.push(ThreadEventRecord {
                id: h(23),
                author: proposer,
                after: Vec::new(),
                backlink: None,
                event: ThreadEvent::Withdrawal(ChatProposalWithdrawal { proposal: p1_id }),
            });
        }
        if include_supersede {
            events.push(ThreadEventRecord {
                id: p2_id,
                author: proposer,
                after: Vec::new(),
                backlink: None,
                event: ThreadEvent::Proposal(ChatProposal {
                    object: target_obj.clone(),
                    base,
                    content: blob_link(3),
                    thread: t_secret,
                    supersedes: Some(p1_id),
                }),
            });
        }

        let edits = if include_accept {
            vec![AcceptingEdit {
                id: h(24),
                author: writer,
                object: target_obj.clone(),
                proposal: p1_id,
            }]
        } else {
            Vec::new()
        };

        let proj = project_threads(events, edits, &allow_all());
        let p1 = proj.proposals.iter().find(|r| r.id == p1_id).unwrap();

        let expected = if include_accept {
            ProposalState::Accepted
        } else if include_reject {
            ProposalState::Rejected
        } else if include_withdraw {
            ProposalState::Withdrawn
        } else if include_supersede {
            ProposalState::Superseded
        } else {
            ProposalState::Proposed
        };
        prop_assert_eq!(p1.state, expected);

        let visible = proj.visible_to(
            &|t| *t == t_main || (can_read_superseding_thread && *t == t_secret),
            &|o| *o == target_obj,
        );
        prop_assert!(visible.refused.is_empty());
        let vp1 = visible.proposals.iter().find(|r| r.id == p1_id).unwrap();
        if expected == ProposalState::Superseded && !can_read_superseding_thread {
            prop_assert!(vp1.superseded_by.is_empty());
            prop_assert_eq!(vp1.state, ProposalState::Proposed);
        }

        let review_current = visible.review(&target_obj, &[base, base]);
        let item = review_current.iter().find(|r| r.record.id == p1_id).unwrap();
        if vp1.state != ProposalState::Proposed {
            prop_assert_eq!(&item.base, &BaseStanding::Closed);
        } else {
            prop_assert_eq!(&item.base, &BaseStanding::Current);
        }

        let other_head = h(99);
        let review_stale = visible.review(&target_obj, &[other_head]);
        let stale_item = review_stale.iter().find(|r| r.record.id == p1_id).unwrap();
        if vp1.state == ProposalState::Proposed {
            prop_assert_eq!(
                &stale_item.base,
                &BaseStanding::Stale {
                    heads: vec![other_head],
                }
            );
        }
    }
}
