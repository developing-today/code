//! Property-based tests for federation slices B08 (`b08_sync_scope`) and
//! B22 (`b22_loop_inform`) (`id-sync`).
//!
//! Run 34 (2026-12-23T16:13:08Z / 2026-12-23T10:13:08-06:00, Rank 2 `386a43f96115d124`).
//! Refs #4406.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b08_sync_scope::{
    Crossing, DivergenceKind, Exclusion, ObjectKind, ScopedRecord, SyncScopeConfig, Withhold,
    crossing, exclusion, plan_exchange, within_capacity,
};
use id_sync::federation::slices::b17_query_grants::{OriginQuery, RelayGrant};
use id_sync::federation::slices::b20_request_identity::{OutcomeId, QueryBinding};
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NoticeError, NoticeKind, Refusal, verify_notice,
};
use id_sync::federation::slices::b31_peer_classes::{
    Direction, GateEvidence, Operation, PeerClass, PeerPolicy,
};
use proptest::prelude::*;

fn full_trust_policy(scope: &str) -> PeerPolicy {
    let mut ops = BTreeSet::new();
    ops.insert(Operation::SendData);
    ops.insert(Operation::AcceptData);
    PeerPolicy {
        peer_id: "peer-internal".to_owned(),
        class: PeerClass::FullyTrusted,
        operations: ops,
        relay_granted: false,
        scope: scope.to_owned(),
        policy_version: 1,
        valid_from: None,
        expires_at: None,
    }
}

fn make_query(
    origin_key: &SigningKey,
    nonce: [u8; 32],
    query_digest: [u8; 32],
    issued_at: u64,
    ttl: u64,
    max_hops: u32,
) -> OriginQuery {
    let binding = QueryBinding {
        query_digest,
        scope: b"scope/r34".to_vec(),
        issued_at,
        expires_at: issued_at.saturating_add(ttl),
        initial_max_hops: max_hops,
    };
    OriginQuery::sign(origin_key, nonce, binding)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// B08 `exclusion` obeys strict precedence: OutsideScope > TenantBoundary >
    /// NotAuthorized > DeletedByPolicy (Content only) > ExpiredRetention.
    #[test]
    fn b08_exclusion_precedence_and_tombstone_allowance(
        scope_match in any::<bool>(),
        domain_match in any::<bool>(),
        authorized in any::<bool>(),
        is_tombstone in any::<bool>(),
        admitted_at in 0_u64..1_000_u64,
        window in 1_u64..500_u64,
        age in 0_u64..1_000_u64,
    ) {
        let cfg = SyncScopeConfig::new("scope-a", "domain-a").with_retention(window);
        let now = admitted_at.saturating_add(age);
        let rec_scope = if scope_match { "scope-a" } else { "scope-b" };
        let rec_domain = if domain_match { "domain-a" } else { "domain-b" };
        let mut rec = if is_tombstone {
            ScopedRecord::tombstone("rec-1", rec_scope, rec_domain, admitted_at)
        } else {
            ScopedRecord::live("rec-1", rec_scope, rec_domain, "dig-1", admitted_at)
        };
        rec.authorized = authorized;

        let content_excl = exclusion(&rec, ObjectKind::Content, &cfg, now);
        let expected_content = if !scope_match {
            Some(Exclusion::OutsideScope)
        } else if !domain_match {
            Some(Exclusion::TenantBoundary)
        } else if !authorized {
            Some(Exclusion::NotAuthorized)
        } else if is_tombstone {
            Some(Exclusion::DeletedByPolicy)
        } else if age >= window {
            Some(Exclusion::ExpiredRetention)
        } else {
            None
        };
        prop_assert_eq!(content_excl, expected_content);

        // Tombstones themselves are never excluded by DeletedByPolicy.
        let tomb_excl = exclusion(&rec, ObjectKind::Tombstone, &cfg, now);
        prop_assert_ne!(tomb_excl, Some(Exclusion::DeletedByPolicy));
    }

    /// B08 `crossing` enforces the B31 peer-class matrix and universal gate:
    /// inbound acceptance with a failing gate is always denied even for FullyTrusted peers.
    #[test]
    fn b08_crossing_respects_gate_and_peer_class(
        sig_ok in any::<bool>(),
        signer_ok in any::<bool>(),
        sem_ok in any::<bool>(),
        scope_ok in any::<bool>(),
        admitted_at in 0_u64..100_u64,
    ) {
        let cfg = SyncScopeConfig::new("scope-a", "domain-a");
        let rec = ScopedRecord::live("rec-1", "scope-a", "domain-a", "d1", admitted_at);
        let policy = full_trust_policy("scope-a");
        let gate = GateEvidence {
            signature_valid: sig_ok,
            signer_authorized: signer_ok,
            semantically_valid: sem_ok,
            scope_authorized: scope_ok,
        };
        let decision = crossing(
            &rec,
            ObjectKind::Content,
            &cfg,
            Some(&policy),
            Direction::Inbound,
            &gate,
            admitted_at.saturating_add(1),
        );
        if gate.passed() {
            prop_assert_eq!(decision, Crossing::Cross);
        } else {
            prop_assert!(matches!(decision, Crossing::Withhold(Withhold::PeerDenied(_))));
        }

        // Unknown / missing policy always fails closed.
        let no_policy = crossing(
            &rec,
            ObjectKind::Content,
            &cfg,
            None,
            Direction::Outbound,
            &GateEvidence::all_pass(),
            admitted_at.saturating_add(1),
        );
        prop_assert!(matches!(no_policy, Crossing::Withhold(Withhold::PeerDenied(_))));
    }

    /// B08 `within_capacity` keeps oldest admissions first (tie-breaking on record_id),
    /// never counts tombstones against capacity, and partitions kept vs held_back disjointly.
    #[test]
    fn b08_within_capacity_deterministic_and_tombstone_free(
        items in prop::collection::vec((0_u64..50_u64, any::<bool>()), 1..20),
        capacity in 0_usize..10_usize,
    ) {
        let cfg = SyncScopeConfig::new("scope-a", "domain-a").with_capacity(capacity);
        let records: Vec<ScopedRecord> = items
            .iter()
            .enumerate()
            .map(|(idx, (admitted, is_tomb))| {
                let id = format!("r-{idx:02}");
                if *is_tomb {
                    ScopedRecord::tombstone(id, "scope-a", "domain-a", *admitted)
                } else {
                    ScopedRecord::live(id, "scope-a", "domain-a", format!("d-{idx}"), *admitted)
                }
            })
            .collect();
        let (kept, held_back) = within_capacity(&records, &cfg, 1_000);
        let live_count = records.iter().filter(|r| !r.is_tombstone()).count();
        prop_assert_eq!(kept.len(), live_count.min(capacity));
        prop_assert_eq!(held_back.len(), live_count.saturating_sub(capacity));

        // Kept records must be sorted by (admitted_at, record_id) and disjoint from held_back.
        for pair in kept.windows(2) {
            prop_assert!(
                (pair[0].admitted_at, &pair[0].record_id)
                    <= (pair[1].admitted_at, &pair[1].record_id)
            );
        }
        let kept_ids: BTreeSet<&str> = kept.iter().map(|r| r.record_id.as_str()).collect();
        for h in &held_back {
            prop_assert!(!kept_ids.contains(h.as_str()));
        }
    }

    /// B08 `plan_exchange` reports identical snapshots as converged, detects content
    /// mismatches without overwriting, and retires local live content on remote tombstone.
    #[test]
    fn b08_plan_exchange_convergence_mismatch_and_tombstone_retirement(
        digest_a in "[a-f0-9]{8}",
        digest_b in "[a-f0-9]{8}",
        admitted in 10_u64..100_u64,
    ) {
        let cfg = SyncScopeConfig::new("scope-a", "domain-a").with_capacity(16);
        let policy = full_trust_policy("scope-a");
        let gate = GateEvidence::all_pass();
        let now = admitted.saturating_add(5);

        let local_same = vec![ScopedRecord::live("k1", "scope-a", "domain-a", digest_a.clone(), admitted)];
        let plan_same = plan_exchange(&cfg, &local_same, &local_same, Some(&policy), &gate, now);
        prop_assert!(plan_same.converged());
        prop_assert!(plan_same.is_empty());

        if digest_a != digest_b {
            let remote_diff = vec![ScopedRecord::live("k1", "scope-a", "domain-a", digest_b, admitted)];
            let plan_diff = plan_exchange(&cfg, &local_same, &remote_diff, Some(&policy), &gate, now);
            prop_assert!(!plan_diff.converged());
            prop_assert!(
                plan_diff
                    .divergence
                    .iter()
                    .any(|d| d.record_id == "k1" && d.kind == DivergenceKind::ContentMismatch)
            );
            prop_assert!(plan_diff.push_content.is_empty());
            prop_assert!(plan_diff.pull_content.is_empty());
        }

        // Remote tombstone retires local live content and pulls tombstone.
        let remote_tomb = vec![ScopedRecord::tombstone("k1", "scope-a", "domain-a", admitted)];
        let plan_retire = plan_exchange(&cfg, &local_same, &remote_tomb, Some(&policy), &gate, now);
        prop_assert_eq!(plan_retire.retire_local, vec!["k1".to_owned()]);
        // Production plan_exchange (b08, both-present tombstone case):
        // the tombstone is absorbed by retiring local content and recorded
        // as a DeletedByPolicy divergence; pull_tombstones is only for
        // tombstones with no local record.
        prop_assert!(plan_retire.pull_tombstones.is_empty());
        prop_assert!(plan_retire
            .divergence
            .iter()
            .any(|d| d.record_id == "k1" && d.kind == DivergenceKind::DeletedByPolicy));
        prop_assert!(plan_retire.push_content.is_empty());
    }

    /// B22 `LoopInformer` transitions cleanly through Run -> DuplicateInFlight ->
    /// complete -> DuplicateCompleted, honors `set_inform_duplicates(false)`,
    /// and verifies all emitted notices while rejecting tampered signatures.
    #[test]
    fn b22_duplicate_lifecycle_and_notice_verification(
        origin_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        outcome in any::<OutcomeId>(),
        issued_at in 100_u64..10_000_u64,
        ttl in 10_u64..1_000_u64,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let query = make_query(&origin_key, nonce, query_digest, issued_at, ttl, 4);
        let now = issued_at.saturating_add(1);

        let mut informer = LoopInformer::new(peer_key, 16, 60);
        // Unaddressed direct arrival must be refused without notice.
        prop_assert!(matches!(
            informer.arrive(&query, &[], false, now),
            Arrival::Refused(Refusal::NotAddressed)
        ));

        // First addressed arrival runs.
        prop_assert!(matches!(informer.arrive(&query, &[], true, now), Arrival::Run));

        // Second arrival while in-flight emits a verified DuplicateInFlight notice.
        match informer.arrive(&query, &[], true, now.saturating_add(1)) {
            Arrival::Duplicate { completed, notice } => {
                prop_assert_eq!(completed, None);
                let mut n = notice.expect("duplicate notice enabled by default");
                prop_assert_eq!(n.kind, NoticeKind::DuplicateInFlight);
                prop_assert!(verify_notice(&query, &n).is_ok());

                // Signature tamper must fail verification.
                n.signature[0] ^= 0xFF;
                prop_assert_eq!(verify_notice(&query, &n), Err(NoticeError::BadSignature));
            }
            other => prop_assert!(false, "expected DuplicateInFlight, got {other:?}"),
        }

        // Complete the request; next duplicate carries cached outcome.
        informer.complete(&query, outcome).unwrap();
        match informer.arrive(&query, &[], true, now.saturating_add(2)) {
            Arrival::Duplicate { completed, notice } => {
                prop_assert_eq!(completed, Some(outcome));
                let n = notice.expect("duplicate notice enabled");
                prop_assert_eq!(n.kind, NoticeKind::DuplicateCompleted { outcome });
                prop_assert!(verify_notice(&query, &n).is_ok());
            }
            other => prop_assert!(false, "expected DuplicateCompleted, got {other:?}"),
        }

        // Turning off duplicate notices suppresses the notice but still deduplicates.
        informer.set_inform_duplicates(false);
        match informer.arrive(&query, &[], true, now.saturating_add(3)) {
            Arrival::Duplicate { completed, notice } => {
                prop_assert_eq!(completed, Some(outcome));
                prop_assert!(notice.is_none());
            }
            other => prop_assert!(false, "expected silent DuplicateCompleted, got {other:?}"),
        }
    }

    /// B22 detects a genuine signed relay loop (A -> B -> A) and emits a verifiable
    /// `NoticeKind::Loop` carrying the full signed grant chain, even when duplicate
    /// notices are disabled; direct self-grant (A -> A) is refused as `SelfGrant`.
    #[test]
    fn b22_signed_loop_detection_and_self_grant_refusal(
        origin_seed in 1_u8..=80_u8,
        a_seed in 81_u8..=160_u8,
        b_seed in 161_u8..=240_u8,
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        issued_at in 100_u64..10_000_u64,
    ) {
        let origin_key = SigningKey::from_bytes(&[origin_seed; 32]);
        let key_a = SigningKey::from_bytes(&[a_seed; 32]);
        let key_b = SigningKey::from_bytes(&[b_seed; 32]);
        let peer_a = key_a.verifying_key().to_bytes();
        let peer_b = key_b.verifying_key().to_bytes();

        let expires_at = issued_at.saturating_add(500);
        let query = make_query(&origin_key, nonce, query_digest, issued_at, 500, 4);
        let now = issued_at.saturating_add(5);

        let mut informer_a = LoopInformer::new(key_a.clone(), 16, 60);
        informer_a.set_inform_duplicates(false);

        // Self-grant (A -> A) must be refused as SelfGrant.
        let self_grant = RelayGrant::issue(&key_a, &query, None, peer_a, expires_at);
        prop_assert!(matches!(
            informer_a.arrive(&query, &[self_grant], false, now),
            Arrival::Refused(Refusal::SelfGrant)
        ));

        // Genuine 2-hop loop: A grants B, B grants back to A.
        let g1 = RelayGrant::issue(&key_a, &query, None, peer_b, expires_at);
        let g2 = RelayGrant::issue(&key_b, &query, Some(&g1), peer_a, expires_at);
        match informer_a.arrive(&query, &[g1, g2], false, now) {
            Arrival::Loop { mut notice } => {
                prop_assert_eq!(notice.kind, NoticeKind::Loop);
                prop_assert_eq!(notice.evidence.len(), 2);
                prop_assert!(verify_notice(&query, &notice).is_ok());

                // Stripping evidence from a loop notice must fail
                // verification. Production verify_notice (b22:401) checks
                // the signature over the notice preimage BEFORE the
                // evidence-shape check, and the preimage covers the
                // evidence, so a stripped notice fails as BadSignature.
                notice.evidence.clear();
                prop_assert_eq!(
                    verify_notice(&query, &notice),
                    Err(NoticeError::BadSignature)
                );
            }
            other => prop_assert!(false, "expected Arrival::Loop, got {other:?}"),
        }
    }
}
