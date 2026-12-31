//! Pass-5 property-based audit suite for `id_store::thread_resolution` (run `064656`).
//!
//! Run telemetry:
//! - Active runtime model: Gemini (executing runtime only exposes the generic name `Gemini`)
//! - UTC timestamp: 2026-12-31T06:46:56Z
//! - Local timestamp: 2026-12-31T00:46:56-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2026-12-31T06:46:56Z|2026-12-31T00:46:56-06:00`
//! - Refs: #7849
//!
//! Invariants covered:
//! 1. Proposal closing precedence is strictly `Accepted > Rejected > Withdrawn > Superseded > Proposed`,
//!    with every closing list preserved and sorted.
//! 2. Concurrent resolution heads on a thread remain side by side (`is_concurrent() == true`)
//!    until a causally subsequent resolution merges them (`is_concurrent() == false`).
//! 3. `ThreadProjection::visible_to` strips unreadable superseding proposals (reverting a
//!    superseded proposal back to `Proposed` to prevent cross-thread existence leaks) and
//!    always clears `refused`.
//! 4. `ThreadProjection::review` derives `BaseStanding::Current`, `Stale` (with sorted deduped
//!    heads), and `Closed` accurately across open and closed proposals.

use id_core::waiting::AuthorKey;
use id_store::chat::{ChatLink, ChatLinkKind};
use id_store::chat_anchor::ObjectRef;
use id_store::thread_resolution::{
    AcceptingEdit, BaseStanding, ChatProposal, ChatProposalRejection, ChatProposalWithdrawal,
    ChatResolution, ProposalState, ThreadAuthority, ThreadEvent, ThreadEventRecord,
    project_threads,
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

fn blob_link(seed: u8) -> ChatLink {
    ChatLink {
        kind: ChatLinkKind::Blob,
        hash: h(180u8.wrapping_add(seed)),
        author: author(1),
        hint: None,
    }
}

#[derive(Debug)]
struct AllowAllWriters {
    resolvers: Vec<AuthorKey>,
    writers: Vec<AuthorKey>,
}

impl ThreadAuthority for AllowAllWriters {
    fn may_resolve(&self, _thread: &Hash, who: &AuthorKey) -> bool {
        self.resolvers.contains(who)
    }

    fn may_write(&self, _object: &ObjectRef, who: &AuthorKey) -> bool {
        self.writers.contains(who)
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// When any combination of closing events targets a proposal, the derived
    /// state obeys `Accepted > Rejected > Withdrawn > Superseded > Proposed`
    /// while preserving all individual closing lists.
    #[test]
    fn prop_closing_precedence_accepted_gt_rejected_gt_withdrawn_gt_superseded(
        has_accept in any::<bool>(),
        has_reject in any::<bool>(),
        has_withdraw in any::<bool>(),
        has_supersede in any::<bool>(),
        salt in 1u8..20u8,
    ) {
        let proposer = author(1);
        let writer = author(2);
        let auth = AllowAllWriters {
            resolvers: vec![proposer, writer],
            writers: vec![writer],
        };
        let target_obj = obj(salt);
        let thread = h(salt);
        let base = h(salt.wrapping_add(30));
        let prop_id = h(salt.wrapping_add(40));

        let mut events = vec![ThreadEventRecord {
            id: prop_id,
            author: proposer,
            after: Vec::new(),
            backlink: None,
            event: ThreadEvent::Proposal(ChatProposal {
                object: target_obj,
                base,
                content: blob_link(1),
                thread,
                supersedes: None,
            }),
        }];

        if has_reject {
            events.push(ThreadEventRecord {
                id: h(salt.wrapping_add(50)),
                author: writer,
                after: vec![prop_id],
                backlink: None,
                event: ThreadEvent::Rejection(ChatProposalRejection {
                    proposal: prop_id,
                    reason: blob_link(2),
                }),
            });
        }
        if has_withdraw {
            events.push(ThreadEventRecord {
                id: h(salt.wrapping_add(60)),
                author: proposer,
                after: vec![prop_id],
                backlink: None,
                event: ThreadEvent::Withdrawal(ChatProposalWithdrawal { proposal: prop_id }),
            });
        }
        if has_supersede {
            events.push(ThreadEventRecord {
                id: h(salt.wrapping_add(70)),
                author: proposer,
                after: vec![prop_id],
                backlink: None,
                event: ThreadEvent::Proposal(ChatProposal {
                    object: target_obj,
                    base,
                    content: blob_link(3),
                    thread,
                    supersedes: Some(prop_id),
                }),
            });
        }

        let mut edits = Vec::new();
        if has_accept {
            edits.push(AcceptingEdit {
                id: h(salt.wrapping_add(80)),
                author: writer,
                object: target_obj,
                proposal: prop_id,
            });
        }

        let proj = project_threads(events, edits, &auth);
        let Some(rec) = proj.proposals.iter().find(|p| p.id == prop_id) else {
            return Err(TestCaseError::fail("proposal missing from projection"));
        };

        let expected = if has_accept {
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
        prop_assert_eq!(rec.state, expected);
        prop_assert_eq!(!rec.accepted_by.is_empty(), has_accept);
        prop_assert_eq!(!rec.rejected_by.is_empty(), has_reject);
        prop_assert_eq!(!rec.withdrawn_by.is_empty(), has_withdraw);
        prop_assert_eq!(!rec.superseded_by.is_empty(), has_supersede);
    }

    /// Concurrent resolutions stay side by side until a causally subsequent
    /// resolution cites both heads and settles the thread.
    #[test]
    fn prop_concurrent_resolution_heads_preserved_until_causal_merge(
        id_a in 1u8..60u8,
        id_b in 61u8..120u8,
        id_c in 121u8..180u8,
    ) {
        let a1 = author(1);
        let a2 = author(2);
        let auth = AllowAllWriters {
            resolvers: vec![a1, a2],
            writers: vec![a1],
        };
        let thread = h(200);
        let r1 = ThreadEventRecord {
            id: h(id_a),
            author: a1,
            after: Vec::new(),
            backlink: None,
            event: ThreadEvent::Resolution(ChatResolution::no_action(thread)),
        };
        let r2 = ThreadEventRecord {
            id: h(id_b),
            author: a2,
            after: Vec::new(),
            backlink: None,
            event: ThreadEvent::Resolution(ChatResolution::no_action(thread)),
        };

        let concurrent = project_threads(vec![r1.clone(), r2.clone()], Vec::new(), &auth);
        let Some(res_conc) = concurrent.resolution_of(&thread) else {
            return Err(TestCaseError::fail("thread resolution missing"));
        };
        prop_assert!(res_conc.is_concurrent());
        prop_assert_eq!(res_conc.heads.len(), 2);
        prop_assert!(res_conc.heads[0].id.as_bytes() < res_conc.heads[1].id.as_bytes());

        let r3 = ThreadEventRecord {
            id: h(id_c),
            author: a1,
            after: vec![h(id_a), h(id_b)],
            backlink: None,
            event: ThreadEvent::Resolution(ChatResolution::no_action(thread)),
        };
        let merged = project_threads(vec![r1, r2, r3], Vec::new(), &auth);
        let Some(res_merged) = merged.resolution_of(&thread) else {
            return Err(TestCaseError::fail("merged resolution missing"));
        };
        prop_assert!(!res_merged.is_concurrent());
        prop_assert_eq!(res_merged.heads.len(), 1);
        prop_assert_eq!(res_merged.heads[0].id, h(id_c));
    }

    /// `visible_to` must hide a superseding proposal from an unreadable thread,
    /// reverting the earlier proposal's visible state to `Proposed` and clearing
    /// `refused` so no cross-thread existence leaks.
    #[test]
    fn prop_visible_to_hides_unreadable_superseder_and_drops_refused(
        salt in 1u8..30u8,
    ) {
        let proposer = author(1);
        let intruder = author(9);
        let auth = AllowAllWriters {
            resolvers: vec![proposer],
            writers: vec![proposer],
        };
        let target_obj = obj(salt);
        let public_thread = h(salt);
        let secret_thread = h(salt.wrapping_add(50));
        let base = h(salt.wrapping_add(90));
        let p1_id = h(salt.wrapping_add(100));
        let p2_id = h(salt.wrapping_add(110));
        let refused_id = h(salt.wrapping_add(120));

        let events = vec![
            ThreadEventRecord {
                id: p1_id,
                author: proposer,
                after: Vec::new(),
                backlink: None,
                event: ThreadEvent::Proposal(ChatProposal {
                    object: target_obj,
                    base,
                    content: blob_link(1),
                    thread: public_thread,
                    supersedes: None,
                }),
            },
            ThreadEventRecord {
                id: p2_id,
                author: proposer,
                after: vec![p1_id],
                backlink: None,
                event: ThreadEvent::Proposal(ChatProposal {
                    object: target_obj,
                    base,
                    content: blob_link(2),
                    thread: secret_thread,
                    supersedes: Some(p1_id),
                }),
            },
            ThreadEventRecord {
                id: refused_id,
                author: intruder,
                after: Vec::new(),
                backlink: None,
                event: ThreadEvent::Resolution(ChatResolution::no_action(public_thread)),
            },
        ];

        let full = project_threads(events, Vec::new(), &auth);
        let expected_refused = vec![refused_id];
        prop_assert_eq!(&full.refused, &expected_refused);
        let Some(full_p1) = full.proposals.iter().find(|p| p.id == p1_id) else {
            return Err(TestCaseError::fail("p1 missing in full projection"));
        };
        prop_assert_eq!(full_p1.state, ProposalState::Superseded);

        let visible = full.visible_to(
            &|t| *t == public_thread,
            &|o| *o == target_obj,
        );
        prop_assert!(visible.refused.is_empty());
        prop_assert_eq!(visible.proposals.len(), 1);
        prop_assert_eq!(visible.proposals[0].id, p1_id);
        prop_assert!(visible.proposals[0].superseded_by.is_empty());
        prop_assert_eq!(visible.proposals[0].state, ProposalState::Proposed);
    }

    /// `review` derives `Current`, `Stale` (with sorted deduplicated heads),
    /// and `Closed` accurately.
    #[test]
    fn prop_review_base_standing_current_stale_and_closed(
        base_seed in 1u8..50u8,
        other_head_a in 51u8..100u8,
        other_head_b in 101u8..150u8,
        withdraw in any::<bool>(),
    ) {
        let proposer = author(1);
        let auth = AllowAllWriters {
            resolvers: vec![proposer],
            writers: vec![proposer],
        };
        let target_obj = obj(5);
        let thread = h(210);
        let base = h(base_seed);
        let prop_id = h(211);

        let mut events = vec![ThreadEventRecord {
            id: prop_id,
            author: proposer,
            after: Vec::new(),
            backlink: None,
            event: ThreadEvent::Proposal(ChatProposal {
                object: target_obj,
                base,
                content: blob_link(4),
                thread,
                supersedes: None,
            }),
        }];
        if withdraw {
            events.push(ThreadEventRecord {
                id: h(212),
                author: proposer,
                after: vec![prop_id],
                backlink: None,
                event: ThreadEvent::Withdrawal(ChatProposalWithdrawal { proposal: prop_id }),
            });
        }

        let proj = project_threads(events, Vec::new(), &auth);
        let head_a = h(other_head_a);
        let head_b = h(other_head_b);

        let rev_current = proj.review(&target_obj, &[head_a, base]);
        prop_assert_eq!(rev_current.len(), 1);
        if withdraw {
            prop_assert_eq!(&rev_current[0].base, &BaseStanding::Closed);
        } else {
            prop_assert_eq!(&rev_current[0].base, &BaseStanding::Current);
        }

        let rev_stale = proj.review(&target_obj, &[head_b, head_a, head_b]);
        prop_assert_eq!(rev_stale.len(), 1);
        if withdraw {
            prop_assert_eq!(&rev_stale[0].base, &BaseStanding::Closed);
        } else {
            let mut expected_heads = vec![head_a, head_b];
            expected_heads.sort_by_key(|x| *x.as_bytes());
            expected_heads.dedup();
            prop_assert_eq!(
                &rev_stale[0].base,
                &BaseStanding::Stale {
                    heads: expected_heads
                }
            );
        }
    }
}
