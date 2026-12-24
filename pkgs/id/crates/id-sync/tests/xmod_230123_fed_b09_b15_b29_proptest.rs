//! Cross-module property-based tests for `b09_anti_entropy`, `b15_peer_priority`,
//! and `b29_receipt_contradiction` (`id-sync` audit batch `20261223-230123`).
//!
//! Covers `Inventory` / `object_digest` / `divergence` symmetry and set-difference
//! exactness, `b15::plan` deterministic priority/routing-advice ordering and `Search`
//! local-first sequencing, and `b29` `RecipientSet::Exact` root/canonical-bytes
//! permutation invariance, `evaluate_commitments` contradiction vs consistency verdicts,
//! and `ContradictionCounter` deduplication and retention expiry.
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b09_anti_entropy::{
    Inventory, diverged_objects, divergence, object_digest,
};
use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, PeerId, RemoteEntry, ResultId, RoutingAdvice, Search, SearchError, SkipReason,
    Source, StopReason, plan,
};
use id_sync::federation::slices::b19_signed_receipt::KeyBytes;
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b29_receipt_contradiction::{
    CommitmentBody, CommitmentError, Contradiction, ContradictionCase, ContradictionCounter,
    InsufficientReason, MismatchDimension, RecipientSet, Verdict, evaluate_commitments,
    finding_statement, sign_commitment, verify_commitment,
};
use id_sync::federation::slices::b31_peer_classes::{Operation, PeerClass, PeerPolicy};
use proptest::prelude::*;

fn peer_name(idx: u8) -> PeerId {
    format!("peer-{idx:02}")
}

fn make_policy(
    peer: &str,
    class: PeerClass,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    PeerPolicy {
        peer_id: peer.to_owned(),
        class,
        operations: BTreeSet::from([Operation::QueryRelay]),
        relay_granted: false,
        scope: "sync/test".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

fn key_bytes(seed: u8) -> KeyBytes {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `b09_anti_entropy`: `object_digest` is deterministic, `diverged_objects` is
    /// symmetric, and `divergence(local, remote)` swaps `missing_local`/`missing_remote`
    /// identically when arguments are reversed.
    #[test]
    fn b09_inventory_divergence_symmetry_and_exact_set_diff(
        obj_a in any::<[u8; 32]>(),
        obj_b in any::<[u8; 32]>(),
        local_a in proptest::collection::btree_set(any::<[u8; 32]>(), 0..6),
        remote_a in proptest::collection::btree_set(any::<[u8; 32]>(), 0..6),
        only_remote_b in proptest::collection::btree_set(any::<[u8; 32]>(), 1..4),
    ) {
        prop_assume!(obj_a != obj_b);
        prop_assert_eq!(object_digest(&obj_a, &local_a), object_digest(&obj_a, &local_a));

        let mut local_map = BTreeMap::new();
        if !local_a.is_empty() {
            local_map.insert(obj_a, local_a.clone());
        }
        let mut remote_map = BTreeMap::new();
        if !remote_a.is_empty() {
            remote_map.insert(obj_a, remote_a.clone());
        }
        remote_map.insert(obj_b, only_remote_b.clone());

        let local_inv = Inventory::from_object_versions(local_map);
        let remote_inv = Inventory::from_object_versions(remote_map);

        // Self-divergence is always empty.
        prop_assert!(divergence(&local_inv, &local_inv).is_empty());
        prop_assert!(divergence(&remote_inv, &remote_inv).is_empty());

        // `diverged_objects` is symmetric.
        let d_lr = diverged_objects(&local_inv.summary(), &remote_inv.summary());
        let d_rl = diverged_objects(&remote_inv.summary(), &local_inv.summary());
        prop_assert_eq!(d_lr, d_rl);

        // `divergence` swaps missing_local and missing_remote when reversed.
        let fwd = divergence(&local_inv, &remote_inv);
        let rev = divergence(&remote_inv, &local_inv);
        prop_assert_eq!(fwd.len(), rev.len());
        for (f, r) in fwd.iter().zip(rev.iter()) {
            prop_assert_eq!(f.object_id, r.object_id);
            prop_assert_eq!(&f.missing_local, &r.missing_remote);
            prop_assert_eq!(&f.missing_remote, &r.missing_local);
        }

        // `obj_b` is present only remotely so it must appear in `missing_local`.
        let div_b = fwd.iter().find(|d| d.object_id == obj_b).unwrap();
        let expected_b: Vec<[u8; 32]> = only_remote_b.iter().copied().collect();
        prop_assert_eq!(&div_b.missing_local, &expected_b);
        prop_assert!(div_b.missing_remote.is_empty());
    }

    /// `b15_peer_priority`: `plan` gates policies/classes/disabled/duplicates, sorts
    /// healthy peers before advised-down peers by ascending priority, and `Search`
    /// enforces local-first ordering and limit/exhausted stopping.
    #[test]
    fn b15_plan_ordering_and_search_local_first_lifecycle(
        req_id_bytes in any::<[u8; 32]>(),
        prio_a in 0u32..50u32,
        prio_b in 0u32..50u32,
        down_a in any::<bool>(),
        local_hit in any::<ResultId>(),
        remote_hit in any::<ResultId>(),
        now in 100u64..10_000u64,
    ) {
        prop_assume!(local_hit != remote_hit);
        let p0 = peer_name(0);
        let p1 = peer_name(1);
        let p2 = peer_name(2);
        let p3 = peer_name(3);

        let remotes = vec![
            RemoteEntry { peer_id: p0.clone(), priority: prio_a },
            RemoteEntry { peer_id: p1.clone(), priority: prio_b },
            RemoteEntry { peer_id: p0.clone(), priority: 0 }, // duplicate
            RemoteEntry { peer_id: p2.clone(), priority: 1 }, // send-only -> forbidden
            RemoteEntry { peer_id: p3.clone(), priority: 2 }, // disabled
        ];
        let mut policies = BTreeMap::new();
        policies.insert(p0.clone(), make_policy(&p0, PeerClass::FullyTrusted, None, None));
        policies.insert(p1.clone(), make_policy(&p1, PeerClass::AcceptSignedFrom, None, None));
        policies.insert(p2.clone(), make_policy(&p2, PeerClass::SendOnly, None, None));
        policies.insert(p3.clone(), make_policy(&p3, PeerClass::FullyTrusted, None, None));

        let disabled = BTreeSet::from([p3.clone()]);
        let advice = RoutingAdvice {
            down: if down_a {
                BTreeSet::from([p0.clone()])
            } else {
                BTreeSet::new()
            },
        };

        let p = plan(
            RequestId(req_id_bytes),
            &remotes,
            &policies,
            &disabled,
            Some(&advice),
            now,
        );

        prop_assert_eq!(p.order.len(), 2);
        if down_a {
            prop_assert_eq!(p.order[0].as_str(), p1.as_str());
            prop_assert_eq!(p.order[1].as_str(), p0.as_str());
        } else if prio_a <= prio_b {
            prop_assert_eq!(p.order[0].as_str(), p0.as_str());
            prop_assert_eq!(p.order[1].as_str(), p1.as_str());
        } else {
            prop_assert_eq!(p.order[0].as_str(), p1.as_str());
            prop_assert_eq!(p.order[1].as_str(), p0.as_str());
        }
        prop_assert!(p.skipped.contains(&(p0, SkipReason::DuplicateEntry)));
        prop_assert!(p.skipped.contains(&(p2, SkipReason::ClassForbidsQuery)));
        prop_assert!(p.skipped.contains(&(p3, SkipReason::Disabled)));

        // Local-first enforcement in `Search`.
        let mut search = Search::new(p.clone(), 2, true, now + 100);
        prop_assert_eq!(search.next(now), Err(SearchError::LocalNotFirst));
        search.record_local(Answer::Found(BTreeSet::from([local_hit]))).unwrap();
        prop_assert_eq!(
            search.record_local(Answer::NotFound),
            Err(SearchError::LocalAlreadyAnswered)
        );

        let first_peer = match search.next(now).unwrap() {
            Next::Ask(peer) => peer,
            Next::Stop(reason) => {
                prop_assert!(false, "expected Ask, got Stop({:?})", reason);
                unreachable!();
            }
        };
        prop_assert_eq!(first_peer.as_str(), p.order[0].as_str());
        search
            .record_remote(&first_peer, Answer::Found(BTreeSet::from([remote_hit])))
            .unwrap();
        prop_assert_eq!(search.next(now).unwrap(), Next::Stop(StopReason::LimitReached));
        let out = search.outcome();
        prop_assert_eq!(out.results.get(&local_hit), Some(&BTreeSet::from([Source::Local])));
        prop_assert_eq!(
            out.results.get(&remote_hit),
            Some(&BTreeSet::from([Source::Remote(first_peer)]))
        );
    }

    /// `b29_receipt_contradiction`: `RecipientSet::Exact` root & `CommitmentBody::canonical_bytes`
    /// are invariant to ordering and duplicates; `evaluate_commitments` detects divergent
    /// commitments on overlapping intervals and returns `Consistent` for identical commitments;
    /// `ContradictionCounter` deduplicates and respects retention expiry.
    #[test]
    fn b29_commitment_canonical_invariance_and_contradiction_evaluation(
        transfer_id in any::<[u8; 32]>(),
        digest_a in any::<[u8; 32]>(),
        digest_b in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        auth_digest in any::<[u8; 32]>(),
        retention_policy in any::<[u8; 32]>(),
        valid_from in 100u64..10_000u64,
        span in 10u64..1_000u64,
        ret_span in 50u64..2_000u64,
    ) {
        prop_assume!(digest_a != digest_b);
        let committer_sk = SigningKey::from_bytes(&[11u8; 32]);
        let committer_vk = committer_sk.verifying_key().to_bytes();
        let mut reg = BindingRegistry::new();
        reg.bind("node:committer", committer_vk).unwrap();

        let k1 = key_bytes(21);
        let k2 = key_bytes(22);
        let k3 = key_bytes(23);
        let set_fwd = RecipientSet::Exact(vec![k1, k2, k3]);
        let set_rev_dup = RecipientSet::Exact(vec![k3, k1, k2, k1]);
        prop_assert_eq!(set_fwd.root(), set_rev_dup.root());
        prop_assert!(set_fwd.contains(&k1));
        prop_assert!(!set_fwd.contains(&key_bytes(99)));

        let valid_until = valid_from + span;
        let now = valid_from + 1;
        let retention_expires = now + ret_span;

        let body_a = CommitmentBody {
            transfer_id,
            payload_digest: digest_a,
            recipients: set_fwd,
            scope: "sync/default".to_owned(),
            policy_digest,
            authorization: auth_digest,
            issued_at: valid_from,
            valid_from,
            valid_until,
            retention_policy,
            retention_expires,
            signer: "node:committer".to_owned(),
            signer_key: committer_vk,
        };
        let body_a_reordered = CommitmentBody {
            recipients: set_rev_dup,
            ..body_a.clone()
        };
        prop_assert_eq!(body_a.canonical_bytes(), body_a_reordered.canonical_bytes());

        // Empty recipients are rejected.
        let empty_body = CommitmentBody {
            recipients: RecipientSet::Exact(Vec::new()),
            ..body_a.clone()
        };
        let signed_empty = sign_commitment(&empty_body, &committer_sk);
        prop_assert_eq!(
            verify_commitment(&reg, &signed_empty, now).unwrap_err(),
            CommitmentError::EmptyRecipients
        );

        let verified_a = verify_commitment(&reg, &sign_commitment(&body_a, &committer_sk), now)
            .unwrap();
        let verified_a2 =
            verify_commitment(&reg, &sign_commitment(&body_a_reordered, &committer_sk), now)
                .unwrap();

        // Identical canonical commitments are consistent.
        let (verdict_same, finding_same) = evaluate_commitments(&verified_a, &verified_a2);
        prop_assert_eq!(
            verdict_same,
            Verdict::InsufficientEvidence(InsufficientReason::Consistent)
        );
        prop_assert!(finding_same.is_none());

        // Divergent payload digest under identical bindings yields DivergentCommitments.
        let body_b = CommitmentBody {
            payload_digest: digest_b,
            ..body_a.clone()
        };
        let verified_b = verify_commitment(&reg, &sign_commitment(&body_b, &committer_sk), now)
            .unwrap();
        let (verdict_div, finding_div) = evaluate_commitments(&verified_a, &verified_b);
        prop_assert_eq!(
            verdict_div,
            Verdict::Contradiction(ContradictionCase::DivergentCommitments)
        );
        let finding: Contradiction = finding_div.unwrap();
        prop_assert!(finding.is_live(now));
        prop_assert!(!finding.is_live(finding.retention_expires + 1));
        prop_assert!(finding_statement(&finding).is_ok());

        // Non-overlapping scope yields Dimension(Scope) mismatch, never a contradiction.
        let body_other_scope = CommitmentBody {
            scope: "sync/other".to_owned(),
            payload_digest: digest_b,
            ..body_a
        };
        let verified_other =
            verify_commitment(&reg, &sign_commitment(&body_other_scope, &committer_sk), now)
                .unwrap();
        let (verdict_scope, finding_scope) =
            evaluate_commitments(&verified_a, &verified_other);
        prop_assert_eq!(
            verdict_scope,
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(MismatchDimension::Scope))
        );
        prop_assert!(finding_scope.is_none());

        // ContradictionCounter deduplicates identical findings and expires them cleanly.
        let mut counter = ContradictionCounter::new();
        counter.record(&finding);
        counter.record(&finding);
        prop_assert_eq!(counter.count_attributable("node:committer", now), 1);
        prop_assert!(counter.meets_threshold("node:committer", 1, now));
        prop_assert_eq!(
            counter.count_attributable("node:committer", finding.retention_expires + 1),
            0
        );
    }
}
