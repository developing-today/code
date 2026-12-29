//! Run 50 cross-module property-based tests for `federation::slices::b21_result_dedup`
//! and `federation::exchange_net` (`Refs #4406`).
//!
//! ABI drift audit note (`Refs #20792`, `Refs #20785`): this property suite
//! exercises host-side federation deduplication and wire conversion in
//! `pkgs/id/crates/id-sync/src/federation/slices/b21_result_dedup.rs` and
//! `pkgs/id/crates/id-sync/src/federation/exchange_net.rs`. It runs strictly
//! on the Rust host layer above the Wasm32 guest ABI defined in
//! `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`, and
//! `pkgs/id/crates/id-worlds/src/sandbox.rs`, with no guest FFI or Roc
//! platform binding drift.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::federation::exchange_net::{
    WireExclusion, WireOffer, WireOutcome, from_wire_outcome, to_wire_outcome,
};
use id_sync::federation::slices::b07_conflict_report::IngestOutcome;
use id_sync::federation::slices::b08_sync_scope::Exclusion;
use id_sync::federation::slices::b09_anti_entropy::Offer;
use id_sync::federation::slices::b21_result_dedup::{
    DedupError, Registration, RequestCoordinator, ResultSet, ShortCircuit,
};
use proptest::prelude::*;

fn arb_ingest_outcome() -> impl Strategy<Value = IngestOutcome> {
    prop_oneof![
        Just(IngestOutcome::Applied),
        any::<[u8; 32]>().prop_map(IngestOutcome::Conflict),
        any::<[u8; 32]>().prop_map(IngestOutcome::Resolved),
        Just(IngestOutcome::Held),
    ]
}

fn arb_exclusion() -> impl Strategy<Value = Exclusion> {
    prop_oneof![
        Just(Exclusion::OutsideScope),
        Just(Exclusion::TenantBoundary),
        Just(Exclusion::NotAuthorized),
        Just(Exclusion::DeletedByPolicy),
        Just(Exclusion::ExpiredRetention),
    ]
}

proptest! {
    #[test]
    fn b21_result_set_merge_conflict_and_order_independent_digest(
        id_a in any::<[u8; 32]>(),
        id_b in any::<[u8; 32]>(),
        body_a in any::<[u8; 32]>(),
        body_a_bad in any::<[u8; 32]>(),
        body_b in any::<[u8; 32]>(),
        peer_1 in any::<[u8; 32]>(),
        peer_2 in any::<[u8; 32]>(),
        proof_1 in proptest::collection::vec(any::<u8>(), 1..32),
        proof_2 in proptest::collection::vec(any::<u8>(), 1..32),
    ) {
        prop_assume!(id_a != id_b);
        prop_assume!(body_a != body_a_bad);
        prop_assume!(peer_1 != peer_2);

        let mut set_ab = ResultSet::new();
        prop_assert_eq!(set_ab.register(id_a, body_a, peer_1, proof_1.clone()), Registration::New);
        prop_assert_eq!(set_ab.register(id_a, body_a, peer_2, proof_2.clone()), Registration::Merged);
        prop_assert_eq!(set_ab.register(id_a, body_a_bad, peer_2, proof_2.clone()), Registration::ConflictingBody);
        prop_assert_eq!(set_ab.register(id_b, body_b, peer_1, proof_1.clone()), Registration::New);
        prop_assert_eq!(set_ab.len(), 2);
        prop_assert_eq!(set_ab.get(&id_a).unwrap().provenance.len(), 2);

        let mut set_ba = ResultSet::new();
        prop_assert_eq!(set_ba.register(id_b, body_b, peer_1, proof_1.clone()), Registration::New);
        prop_assert_eq!(set_ba.register(id_a, body_a, peer_2, proof_2), Registration::New);
        prop_assert_eq!(set_ba.register(id_a, body_a, peer_1, proof_1), Registration::Merged);
        prop_assert_eq!(set_ab.digest(), set_ba.digest());
    }

    #[test]
    fn b21_coordinator_attach_complete_cache_reauth_evict_and_capacity(
        req_1 in any::<[u8; 32]>(),
        req_2 in any::<[u8; 32]>(),
        res_1 in any::<[u8; 32]>(),
        res_wrong in any::<[u8; 32]>(),
        result_id in any::<[u8; 32]>(),
        body in any::<[u8; 32]>(),
        peer in any::<[u8; 32]>(),
        now in 10u64..10_000u64,
    ) {
        prop_assume!(req_1 != req_2);
        prop_assume!(res_1 != res_wrong);

        let mut coord = RequestCoordinator::new(1);
        let expires_at = now + 500;
        prop_assert_eq!(
            coord.observe(req_1, res_1, expires_at, now),
            ShortCircuit::NewWork { reservation: res_1 }
        );
        prop_assert_eq!(
            coord.observe(req_1, res_wrong, expires_at, now + 1),
            ShortCircuit::Attached {
                reservation: res_1,
                attachments: 1,
            }
        );
        // Capacity 1 is full for a second unexpired request.
        prop_assert_eq!(
            coord.observe(req_2, res_wrong, expires_at, now + 1),
            ShortCircuit::LedgerFull
        );

        let mut results = ResultSet::new();
        results.register(result_id, body, peer, vec![1, 2, 3]);
        prop_assert_eq!(
            coord.complete(req_1, res_wrong, results.clone()),
            Err(DedupError::ReservationMismatch)
        );
        prop_assert_eq!(coord.complete(req_1, res_1, results.clone()), Ok(()));

        let cached = coord.observe(req_1, res_wrong, expires_at, now + 2);
        prop_assert_eq!(cached.clone(), ShortCircuit::Cached { results });
        prop_assert_eq!(
            cached.reauthorized(|_| false),
            ShortCircuit::ReauthorizationDenied
        );

        prop_assert!(coord.evict_results(&req_1, now + 3));
        prop_assert_eq!(
            coord.observe(req_1, res_wrong, expires_at, now + 4),
            ShortCircuit::ResultEvicted { reservation: res_1 }
        );

        // At expiry, observe returns Expired and prune reclaims capacity.
        prop_assert_eq!(
            coord.observe(req_1, res_wrong, expires_at, expires_at),
            ShortCircuit::Expired
        );
        prop_assert_eq!(coord.prune(expires_at), 1);
        prop_assert!(coord.is_empty());
    }

    #[test]
    fn exchange_net_wire_outcome_and_exclusion_bijective_and_postcard_roundtrip(
        outcome in arb_ingest_outcome(),
        excl in arb_exclusion(),
    ) {
        let ok_res = Ok(outcome);
        let wire_res = to_wire_outcome(&ok_res);
        let back = from_wire_outcome(wire_res).unwrap();
        prop_assert_eq!(back, outcome);

        let wire_out = WireOutcome::from(&outcome);
        let bytes = postcard::to_allocvec(&wire_out).unwrap();
        let decoded: WireOutcome = postcard::from_bytes(&bytes).unwrap();
        prop_assert_eq!(IngestOutcome::from(decoded), outcome);

        let wire_ex = WireExclusion::from(&excl);
        let ex_bytes = postcard::to_allocvec(&wire_ex).unwrap();
        let ex_decoded: WireExclusion = postcard::from_bytes(&ex_bytes).unwrap();
        prop_assert_eq!(Exclusion::from(ex_decoded), excl);
    }

    #[test]
    fn exchange_net_wire_offer_roundtrip_and_postcard_codec(
        send in proptest::collection::vec(any::<[u8; 32]>(), 0..8),
        withheld_raw in proptest::collection::vec((any::<[u8; 32]>(), arb_exclusion()), 0..8),
        refused_by_remote in proptest::collection::vec(any::<[u8; 32]>(), 0..8),
    ) {
        let offer = Offer {
            send,
            withheld: withheld_raw,
            refused_by_remote,
        };
        let wire = WireOffer::from(&offer);
        let encoded = postcard::to_allocvec(&wire).unwrap();
        let decoded: WireOffer = postcard::from_bytes(&encoded).unwrap();
        let back = Offer::from(decoded);
        prop_assert_eq!(back, offer);
    }
}
