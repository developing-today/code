//! Cross-module property-based tests for `federation::slices::b08_sync_scope`
//! and `federation::slices::b21_result_dedup`
//! (audit batch `20261223-121020`, slice `fed_b08_b21_scope_dedup`).
//!
//! ABI.md drift audit (20261228-020454, base `e8fb7a73bdd0`, Refs #20792, Refs #20785):
//! Verified pure safe Rust with zero `unsafe` blocks, zero `extern "C"` or
//! `#[no_mangle]` FFI exports, and zero Roc host ABI shims; no drift against
//! `pkgs/id/examples/roc-world/ABI.md` or `pkgs/id/examples/roc-web-wasm/ABI.md`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::federation::slices::b08_sync_scope::{
    Exclusion, ObjectKind, ScopedRecord, SyncScopeConfig, exclusion, within_capacity,
};
use id_sync::federation::slices::b21_result_dedup::{
    DedupError, Registration, RequestCoordinator, ResultSet, ShortCircuit, reauthorize,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_b08_exclusion_priority_and_retention_boundary(
        admitted_at in 0_u64..1_000_000_u64,
        window in 1_u64..100_000_u64,
        wrong_scope in any::<bool>(),
        wrong_domain in any::<bool>(),
        authorized in any::<bool>(),
        tombstone in any::<bool>(),
    ) {
        let cfg = SyncScopeConfig::new("scope-a", "tenant-a").with_retention(window);
        let mut rec = if tombstone {
            ScopedRecord::tombstone(
                "rec-1",
                if wrong_scope { "scope-b" } else { "scope-a" },
                if wrong_domain { "tenant-b" } else { "tenant-a" },
                admitted_at,
            )
        } else {
            ScopedRecord::live(
                "rec-1",
                if wrong_scope { "scope-b" } else { "scope-a" },
                if wrong_domain { "tenant-b" } else { "tenant-a" },
                "digest-1",
                admitted_at,
            )
        };
        rec.authorized = authorized;

        let now_live = admitted_at + window - 1;
        let now_expired = admitted_at + window;

        let expected_content = if wrong_scope {
            Some(Exclusion::OutsideScope)
        } else if wrong_domain {
            Some(Exclusion::TenantBoundary)
        } else if !authorized {
            Some(Exclusion::NotAuthorized)
        } else if tombstone {
            Some(Exclusion::DeletedByPolicy)
        } else {
            None
        };
        prop_assert_eq!(exclusion(&rec, ObjectKind::Content, &cfg, now_live), expected_content);

        // Tombstone object crosses even when content is deleted by policy.
        if !wrong_scope && !wrong_domain && authorized && tombstone {
            prop_assert_eq!(exclusion(&rec, ObjectKind::Tombstone, &cfg, now_live), None);
            prop_assert_eq!(
                exclusion(&rec, ObjectKind::Tombstone, &cfg, now_expired),
                Some(Exclusion::ExpiredRetention)
            );
        }

        // At exact retention boundary, live record becomes ExpiredRetention.
        if !wrong_scope && !wrong_domain && authorized && !tombstone {
            prop_assert!(!cfg.expired(&rec, now_live));
            prop_assert!(cfg.expired(&rec, now_expired));
            prop_assert_eq!(
                exclusion(&rec, ObjectKind::Content, &cfg, now_expired),
                Some(Exclusion::ExpiredRetention)
            );
        }
    }

    #[test]
    fn prop_b08_within_capacity_is_bounded_and_sorted(
        cap in 0_usize..=8,
        admissions in prop::collection::vec(0_u64..500_u64, 0..=16),
    ) {
        let cfg = SyncScopeConfig::new("s", "t").with_capacity(cap);
        let mut records: Vec<ScopedRecord> = admissions
            .iter()
            .enumerate()
            .map(|(i, &at)| ScopedRecord::live(format!("r-{i:02}"), "s", "t", format!("d-{i}"), at))
            .collect();
        // Add a tombstone that must not consume capacity.
        records.push(ScopedRecord::tombstone("r-tomb", "s", "t", 0));

        let (kept, held_back) = within_capacity(&records, &cfg, 1_000);
        prop_assert!(kept.len() <= cap);
        prop_assert_eq!(kept.len() + held_back.len(), admissions.len());
        for pair in kept.windows(2) {
            let lhs = (pair[0].admitted_at, &pair[0].record_id);
            let rhs = (pair[1].admitted_at, &pair[1].record_id);
            prop_assert!(lhs <= rhs);
        }
    }

    #[test]
    fn prop_b21_result_set_dedup_provenance_and_order_independent_digest(
        id_a in any::<[u8; 32]>(),
        id_b in any::<[u8; 32]>(),
        body_a in any::<[u8; 32]>(),
        body_b in any::<[u8; 32]>(),
        peer_1 in any::<[u8; 32]>(),
        peer_2 in any::<[u8; 32]>(),
        proof_1 in prop::collection::vec(any::<u8>(), 1..16),
        proof_2 in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        prop_assume!(id_a != id_b);
        prop_assume!(peer_1 != peer_2);
        prop_assume!(body_a != body_b);

        let mut set_ab = ResultSet::new();
        prop_assert_eq!(set_ab.register(id_a, body_a, peer_1, proof_1.clone()), Registration::New);
        prop_assert_eq!(set_ab.register(id_a, body_a, peer_2, proof_2.clone()), Registration::Merged);
        prop_assert_eq!(set_ab.register(id_a, body_b, peer_2, vec![9]), Registration::ConflictingBody);
        prop_assert_eq!(set_ab.register(id_b, body_b, peer_1, proof_1.clone()), Registration::New);

        let mut set_ba = ResultSet::new();
        prop_assert_eq!(set_ba.register(id_b, body_b, peer_1, proof_1.clone()), Registration::New);
        prop_assert_eq!(set_ba.register(id_a, body_a, peer_2, proof_2), Registration::New);
        prop_assert_eq!(set_ba.register(id_a, body_a, peer_1, proof_1), Registration::Merged);

        prop_assert_eq!(set_ab.len(), 2);
        prop_assert_eq!(set_ab.digest(), set_ba.digest());
        prop_assert_eq!(set_ab.get(&id_a).unwrap().provenance.len(), 2);
        prop_assert!(reauthorize(&set_ab, |_| true));
        prop_assert!(!reauthorize(&set_ab, |k| *k != peer_2));
    }

    #[test]
    fn prop_b21_coordinator_lifecycle_eviction_and_reauthorization(
        req_id in any::<[u8; 32]>(),
        res_1 in any::<[u8; 32]>(),
        res_2 in any::<[u8; 32]>(),
        peer_ok in any::<[u8; 32]>(),
        now in 100_u64..10_000_u64,
        ttl in 10_u64..1_000_u64,
    ) {
        prop_assume!(res_1 != res_2);
        let expires_at = now + ttl;
        let mut coord = RequestCoordinator::new(1);

        prop_assert_eq!(
            coord.observe(req_id, res_1, expires_at, now),
            ShortCircuit::NewWork { reservation: res_1 }
        );
        prop_assert_eq!(
            coord.observe(req_id, res_2, expires_at, now + 1),
            ShortCircuit::Attached {
                reservation: res_1,
                attachments: 1,
            }
        );

        let mut results = ResultSet::new();
        results.register([1; 32], [2; 32], peer_ok, vec![7, 8]);

        prop_assert_eq!(
            coord.complete(req_id, res_2, results.clone()),
            Err(DedupError::ReservationMismatch)
        );
        prop_assert_eq!(coord.complete(req_id, res_1, results.clone()), Ok(()));
        // Idempotent repeat completion succeeds.
        prop_assert_eq!(coord.complete(req_id, res_1, results.clone()), Ok(()));

        let cached = coord.observe(req_id, res_2, expires_at, now + 2);
        prop_assert_eq!(cached.clone().reauthorized(|k| *k == peer_ok), ShortCircuit::Cached { results });
        prop_assert_eq!(cached.reauthorized(|_| false), ShortCircuit::ReauthorizationDenied);

        // Eviction reports ResultEvicted without rerunning until expiry.
        prop_assert!(coord.evict_results(&req_id, now + 3));
        prop_assert_eq!(
            coord.observe(req_id, res_2, expires_at, now + 4),
            ShortCircuit::ResultEvicted { reservation: res_1 }
        );
        prop_assert_eq!(coord.observe(req_id, res_2, expires_at, expires_at), ShortCircuit::Expired);
        prop_assert_eq!(coord.prune(expires_at), 1);
        prop_assert!(coord.is_empty());
    }
}
