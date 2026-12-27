//! Property-based tests for `id_store::thread_resolution` projection and visibility invariants.
//!
//! Producer audit batch: 2026-12-25T22:52:04Z (Refs #4405, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::waiting::AuthorKey;
use id_store::chat_anchor::ObjectRef;
use id_store::thread_resolution::{
    CHAT_PROPOSAL_KIND, CHAT_PROPOSAL_REJECTION_KIND, CHAT_PROPOSAL_WITHDRAWAL_KIND,
    CHAT_RESOLUTION_KIND, ChatProposalWithdrawal, ChatResolution, ResolutionKind, ThreadAuthority,
    ThreadEvent, ThreadEventError, ThreadEventRecord, check_thread_event, is_thread_event_kind,
    project_threads,
};
use p2panda_core::Hash;
use proptest::prelude::*;

struct AllowSingleAuthor(AuthorKey);

impl ThreadAuthority for AllowSingleAuthor {
    fn may_resolve(&self, _thread: &Hash, author: &AuthorKey) -> bool {
        *author == self.0
    }

    fn may_write(&self, _object: &ObjectRef, author: &AuthorKey) -> bool {
        *author == self.0
    }
}

proptest! {
    #[test]
    fn is_thread_event_kind_matches_exact_four_constants(kind in "\\p{C}{0,40}") {
        let expected = matches!(
            kind.as_str(),
            CHAT_RESOLUTION_KIND
                | CHAT_PROPOSAL_KIND
                | CHAT_PROPOSAL_REJECTION_KIND
                | CHAT_PROPOSAL_WITHDRAWAL_KIND
        );
        prop_assert_eq!(is_thread_event_kind(&kind), expected);
    }

    #[test]
    fn no_action_and_withdrawal_check_and_kind_mismatch_rules(
        thread_bytes in any::<[u8; 32]>(),
        proposal_bytes in any::<[u8; 32]>(),
        wrong_kind in "[a-z0-9.-]{1,24}",
    ) {
        let thread = Hash::from_bytes(thread_bytes);
        let res = ChatResolution::no_action(thread);
        prop_assert!(res.check().is_ok());

        let mut bad_edit = ChatResolution::no_action(thread);
        bad_edit.kind = ResolutionKind::Edit;
        prop_assert!(matches!(bad_edit.check(), Err(ThreadEventError::Field(_))));

        let ev_res = ThreadEvent::Resolution(res);
        prop_assert!(check_thread_event(CHAT_RESOLUTION_KIND, &ev_res).is_ok());
        if wrong_kind != CHAT_RESOLUTION_KIND {
            prop_assert!(matches!(
                check_thread_event(&wrong_kind, &ev_res),
                Err(ThreadEventError::KindMismatch { .. })
            ), "expected KindMismatch");
        }

        let ev_wd = ThreadEvent::Withdrawal(ChatProposalWithdrawal {
            proposal: Hash::from_bytes(proposal_bytes),
        });
        prop_assert!(check_thread_event(CHAT_PROPOSAL_WITHDRAWAL_KIND, &ev_wd).is_ok());
        prop_assert!(matches!(
            check_thread_event(CHAT_RESOLUTION_KIND, &ev_wd),
            Err(ThreadEventError::KindMismatch { .. })
        ), "expected KindMismatch");
    }

    #[test]
    fn project_threads_is_order_and_duplicate_invariant_and_respects_visibility(
        thread_bytes in any::<[u8; 32]>(),
        authorized in any::<[u8; 32]>(),
        unauthorized in any::<[u8; 32]>(),
        ids in prop::collection::vec(any::<[u8; 32]>(), 1..=6),
    ) {
        prop_assume!(authorized != unauthorized);
        let thread = Hash::from_bytes(thread_bytes);
        let auth = AllowSingleAuthor(authorized);

        // Build a causal chain of authorized resolutions plus one unauthorized refusal.
        let mut records = Vec::new();
        let mut prev: Option<Hash> = None;
        for (i, raw_id) in ids.iter().enumerate() {
            let id = Hash::from_bytes(*raw_id);
            let author = if i % 2 == 0 { authorized } else { unauthorized };
            records.push(ThreadEventRecord {
                id,
                author,
                after: prev.into_iter().collect(),
                backlink: None,
                event: ThreadEvent::Resolution(ChatResolution::no_action(thread)),
            });
            if author == authorized {
                prev = Some(id);
            }
        }

        let forward = project_threads(records.clone(), [], &auth);

        // Reverse order with duplicates must yield the exact same projection when IDs are unique.
        let mut unique_ids = std::collections::BTreeSet::new();
        if ids.iter().all(|b| unique_ids.insert(*b)) {
            let mut rev_dup = records.clone();
            rev_dup.reverse();
            rev_dup.extend(records);
            let reversed = project_threads(rev_dup, [], &auth);
            prop_assert_eq!(&forward, &reversed);
        }

        // Hidden viewer sees no resolutions, no proposals, and no refused audit IDs.
        let hidden = forward.visible_to(&|_| false, &|_| false);
        prop_assert!(hidden.resolutions.is_empty());
        prop_assert!(hidden.proposals.is_empty());
        prop_assert!(hidden.refused.is_empty());
    }
}
