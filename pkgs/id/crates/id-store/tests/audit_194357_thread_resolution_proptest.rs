//! Property-based tests for `id_store::thread_resolution` (audit batch 194357).
//!
//! Covers event-kind validation (`is_thread_event_kind`, `check_thread_event`),
//! `ChatResolution::check` field invariants, `project_threads` permutation
//! invariance and duplicate-delivery idempotence, proposal lifecycle precedence
//! (`Accepted > Rejected > Withdrawn > Superseded > Proposed`), staleness review
//! (`BaseStanding`), and `visible_to` edge-leakage filtering.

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

fn author(seed: u8) -> AuthorKey {
    [seed; 32]
}

fn obj(seed: u8) -> ObjectRef {
    ObjectRef::new(
        h(100u8.wrapping_add(seed)),
        author(100u8.wrapping_add(seed)),
    )
}

fn blob(seed: u8) -> ChatLink {
    ChatLink {
        kind: ChatLinkKind::Blob,
        hash: h(200u8.wrapping_add(seed)),
        author: author(1),
        hint: None,
    }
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

struct DenyAll;

impl ThreadAuthority for DenyAll {
    fn may_resolve(&self, _thread: &Hash, _author: &AuthorKey) -> bool {
        false
    }
    fn may_write(&self, _object: &ObjectRef, _author: &AuthorKey) -> bool {
        false
    }
}

proptest! {
    #[test]
    fn thread_event_kind_and_check_enforce_matching_kind(
        thread_seed in any::<u8>(),
        obj_seed in any::<u8>(),
        edit_seed in any::<u8>(),
        blob_seed in any::<u8>(),
    ) {
        prop_assert!(is_thread_event_kind(CHAT_RESOLUTION_KIND));
        prop_assert!(is_thread_event_kind(CHAT_PROPOSAL_KIND));
        prop_assert!(is_thread_event_kind(CHAT_PROPOSAL_REJECTION_KIND));
        prop_assert!(is_thread_event_kind(CHAT_PROPOSAL_WITHDRAWAL_KIND));
        prop_assert!(!is_thread_event_kind("chat.message.v1"));

        let res = ThreadEvent::Resolution(ChatResolution::edit(h(thread_seed), obj(obj_seed), h(edit_seed)));
        prop_assert!(check_thread_event(CHAT_RESOLUTION_KIND, &res).is_ok());
        prop_assert_eq!(
            check_thread_event(CHAT_PROPOSAL_KIND, &res),
            Err(ThreadEventError::KindMismatch { kind: CHAT_PROPOSAL_KIND.to_owned() })
        );

        let dec = ChatResolution::decision(h(thread_seed), blob(blob_seed)).expect("valid decision");
        prop_assert!(dec.check().is_ok());
        prop_assert!(ChatResolution::no_action(h(thread_seed)).check().is_ok());

        // Malformed edit resolution with extra summary must fail check().
        let mut bad = ChatResolution::edit(h(thread_seed), obj(obj_seed), h(edit_seed));
        bad.summary = Some(blob(blob_seed));
        prop_assert!(bad.check().is_err());
    }

    #[test]
    fn project_threads_is_permutation_and_duplicate_invariant(
        thread_seed in 1u8..16,
        obj_seed in 1u8..16,
        base_seed in 1u8..16,
        accept in any::<bool>(),
        reject in any::<bool>(),
        withdraw in any::<bool>(),
        supersede in any::<bool>(),
    ) {
        let proposer = author(10);
        let writer = author(20);
        let target_obj = obj(obj_seed);
        let base_hash = h(base_seed);
        let thread_hash = h(thread_seed);

        let mut events = vec![
            ThreadEventRecord {
                id: h(1),
                author: proposer,
                after: vec![],
                backlink: None,
                event: ThreadEvent::Proposal(ChatProposal {
                    object: target_obj.clone(),
                    base: base_hash,
                    content: blob(1),
                    thread: thread_hash,
                    supersedes: None,
                }),
            },
            ThreadEventRecord {
                id: h(2),
                author: writer,
                after: vec![],
                backlink: None,
                event: ThreadEvent::Resolution(ChatResolution::no_action(thread_hash)),
            },
        ];

        if reject {
            events.push(ThreadEventRecord {
                id: h(3),
                author: writer,
                after: vec![h(1)],
                backlink: None,
                event: ThreadEvent::Rejection(ChatProposalRejection {
                    proposal: h(1),
                    reason: blob(2),
                }),
            });
        }
        if withdraw {
            events.push(ThreadEventRecord {
                id: h(4),
                author: proposer,
                after: vec![h(1)],
                backlink: None,
                event: ThreadEvent::Withdrawal(ChatProposalWithdrawal { proposal: h(1) }),
            });
        }
        if supersede {
            events.push(ThreadEventRecord {
                id: h(5),
                author: proposer,
                after: vec![h(1)],
                backlink: None,
                event: ThreadEvent::Proposal(ChatProposal {
                    object: target_obj.clone(),
                    base: base_hash,
                    content: blob(3),
                    thread: thread_hash,
                    supersedes: Some(h(1)),
                }),
            });
        }

        let edits = if accept {
            vec![AcceptingEdit {
                id: h(6),
                author: writer,
                object: target_obj.clone(),
                proposal: h(1),
            }]
        } else {
            vec![]
        };

        let fwd = project_threads(events.clone(), edits.clone(), &AllowAll);
        let mut rev_events = events.clone();
        rev_events.reverse();
        let rev = project_threads(rev_events, edits.clone(), &AllowAll);
        prop_assert_eq!(&fwd, &rev);

        // Duplicate delivery idempotence.
        let mut doubled_events = events.clone();
        doubled_events.extend(events);
        let mut doubled_edits = edits.clone();
        doubled_edits.extend(edits);
        let dup = project_threads(doubled_events, doubled_edits, &AllowAll);
        prop_assert_eq!(&fwd, &dup);

        // Verify fixed precedence: Accepted > Rejected > Withdrawn > Superseded > Proposed.
        let p1 = fwd.proposals.iter().find(|p| p.id == h(1)).expect("proposal 1");
        let expected_state = if accept {
            ProposalState::Accepted
        } else if reject {
            ProposalState::Rejected
        } else if withdraw {
            ProposalState::Withdrawn
        } else if supersede {
            ProposalState::Superseded
        } else {
            ProposalState::Proposed
        };
        prop_assert_eq!(p1.state, expected_state);

        // Review standing matches state and head membership.
        let review_current = fwd.review(&target_obj, &[base_hash]);
        let r1 = review_current.iter().find(|r| r.record.id == h(1)).expect("review p1");
        if expected_state == ProposalState::Proposed {
            prop_assert_eq!(&r1.base, &BaseStanding::Current);
            let review_stale = fwd.review(&target_obj, &[h(99)]);
            let r1_stale = review_stale.iter().find(|r| r.record.id == h(1)).expect("stale p1");
            prop_assert_eq!(
                &r1_stale.base,
                &BaseStanding::Stale { heads: vec![h(99)] }
            );
        } else {
            prop_assert_eq!(&r1.base, &BaseStanding::Closed);
        }
    }

    #[test]
    fn unauthorized_resolutions_and_rejections_are_refused_and_hidden_by_visible_to(
        thread_seed in 1u8..32,
        obj_seed in 1u8..32,
    ) {
        let thread_hash = h(thread_seed);
        let target_obj = obj(obj_seed);
        let events = vec![
            ThreadEventRecord {
                id: h(10),
                author: author(1),
                after: vec![],
                backlink: None,
                event: ThreadEvent::Resolution(ChatResolution::no_action(thread_hash)),
            },
            ThreadEventRecord {
                id: h(11),
                author: author(2),
                after: vec![],
                backlink: None,
                event: ThreadEvent::Proposal(ChatProposal {
                    object: target_obj.clone(),
                    base: h(50),
                    content: blob(5),
                    thread: thread_hash,
                    supersedes: None,
                }),
            },
            ThreadEventRecord {
                id: h(12),
                author: author(3),
                after: vec![],
                backlink: None,
                event: ThreadEvent::Rejection(ChatProposalRejection {
                    proposal: h(11),
                    reason: blob(6),
                }),
            },
        ];

        let proj = project_threads(events, [], &DenyAll);
        prop_assert!(proj.resolutions.is_empty());
        prop_assert!(proj.refused.contains(&h(10)));
        prop_assert!(proj.refused.contains(&h(12)));

        // Visibility view drops refused IDs and unreadable objects/threads.
        let hidden = proj.visible_to(&|_| false, &|_| true);
        prop_assert!(hidden.resolutions.is_empty());
        prop_assert!(hidden.proposals.is_empty());
        prop_assert!(hidden.refused.is_empty());

        let visible = proj.visible_to(&|_| true, &|_| true);
        prop_assert_eq!(visible.proposals.len(), 1);
        prop_assert!(visible.refused.is_empty());
    }
}
