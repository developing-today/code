#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based tests for `canonical_envelope`,
//! `federation::slices::b02_key_revocation`, `b06_rejection_events`, and
//! `b15_peer_priority` (`#4406`, `#20785`).
//!
//! Covers:
//! - `canonical_envelope`: `ReplyRouteV1::encode` / `decode` / `hash` round-trips,
//!   `check_reply_route_floor`, and panic-free `CanonicalEnvelopeV1::decode` on
//!   arbitrary bytes.
//! - `b02_key_revocation`: `RevocationRecord::covers` half-open `[from, until)`
//!   boundary semantics and `RevocationRegistry` key/peer blocking across
//!   bounded vs indefinite revocations.
//! - `b06_rejection_events`: `RejectionLog::verify_chain` on empty/initial logs
//!   and `REASON_CLASSES` non-empty schema table.
//! - `b15_peer_priority`: `plan` priority ordering + disabled/no-policy skipping,
//!   and `Search` local-first ordering (`LocalNotFirst` enforcement) + remote
//!   progression.

use std::collections::{BTreeMap, BTreeSet};

use id_sync::canonical_envelope::{
    CanonicalEnvelopeV1, ReplyRouteV1, check_reply_route_floor,
};
use id_sync::federation::slices::b02_key_revocation::{
    RevocationReason, RevocationRecord, RevocationRegistry, RevocationSubject,
};
use id_sync::federation::slices::b06_rejection_events::{GENESIS, REASON_CLASSES, RejectionLog};
use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, RemoteEntry, Search, SearchError, SkipReason, StopReason, plan,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b31_peer_classes::{Operation, PeerClass, PeerPolicy};
use proptest::prelude::*;

fn peer_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,15}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn canonical_envelope_reply_route_round_trip_and_panic_free_decode(
        address in prop::collection::vec(any::<u8>(), 1..64),
        correlation in prop::option::of(prop::collection::vec(any::<u8>(), 1..32)),
        tier in 0u8..=4,
        raw in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let route = ReplyRouteV1 {
            adapter: "quic".to_owned(),
            address,
            min_security_tier: tier,
            correlation,
        };
        let encoded = route.encode().unwrap();
        let decoded = ReplyRouteV1::decode(&encoded).unwrap();
        prop_assert_eq!(&decoded, &route);
        prop_assert_eq!(decoded.hash().unwrap(), route.hash().unwrap());
        let _ = check_reply_route_floor(&route);

        // Arbitrary byte decode never panics.
        let _ = ReplyRouteV1::decode(&raw);
        let _ = CanonicalEnvelopeV1::decode(&raw);
    }

    #[test]
    fn b02_revocation_record_interval_and_registry_blocking(
        key_bytes in any::<[u8; 32]>(),
        peer_id in peer_id_strategy(),
        from in 100u64..10_000,
        span in 1u64..500,
    ) {
        let until = from.saturating_add(span);
        let bounded = RevocationRecord {
            record_id: "rev-1".to_owned(),
            subject: RevocationSubject::Key(key_bytes),
            effective_from: from,
            effective_until: Some(until),
            reason: RevocationReason::AdministrativeDisable,
            recorded_at: from,
        };
        prop_assert!(bounded.interval_valid());
        prop_assert!(!bounded.covers(from - 1));
        prop_assert!(bounded.covers(from));
        prop_assert!(!bounded.covers(until));

        let mut reg = RevocationRegistry::new();
        prop_assert!(!reg.is_key_blocked_at(&key_bytes, from));
        reg.apply_revocation(bounded).unwrap();
        prop_assert!(reg.is_key_blocked_at(&key_bytes, from));
        prop_assert!(!reg.is_key_blocked_at(&key_bytes, until));

        // Indefinite peer revocation blocks at and after effective_from.
        let indef = RevocationRecord {
            record_id: "rev-2".to_owned(),
            subject: RevocationSubject::Peer(peer_id.clone()),
            effective_from: from,
            effective_until: None,
            reason: RevocationReason::PeerCompromise,
            recorded_at: from,
        };
        reg.apply_revocation(indef).unwrap();
        prop_assert!(!reg.is_peer_blocked_at(&peer_id, from - 1));
        prop_assert!(reg.is_peer_blocked_at(&peer_id, from));
        prop_assert!(reg.is_peer_blocked_at(&peer_id, until + 10_000));
    }

    #[test]
    fn b15_peer_priority_orders_eligible_peers_and_enforces_local_first(
        req_bytes in any::<[u8; 32]>(),
        peer_hi in peer_id_strategy(),
        peer_lo in peer_id_strategy(),
        peer_unpol in peer_id_strategy(),
        prio_lo in 0u32..500,
        prio_gap in 1u32..500,
        res_id in any::<[u8; 32]>(),
        now in 1_000u64..10_000,
    ) {
        prop_assume!(peer_hi != peer_lo && peer_hi != peer_unpol && peer_lo != peer_unpol);
        let prio_hi = prio_lo.saturating_add(prio_gap);

        let make_policy = |pid: &str| PeerPolicy {
            peer_id: pid.to_owned(),
            class: PeerClass::FullyTrusted,
            operations: BTreeSet::from([Operation::AcceptData, Operation::SendData]),
            relay_granted: false,
            scope: "default".to_owned(),
            policy_version: 1,
            valid_from: Some(now - 10),
            expires_at: Some(now + 1_000),
        };

        let mut policies = BTreeMap::new();
        policies.insert(peer_hi.clone(), make_policy(&peer_hi));
        policies.insert(peer_lo.clone(), make_policy(&peer_lo));

        let remotes = vec![
            RemoteEntry {
                peer_id: peer_hi.clone(),
                priority: prio_hi,
            },
            RemoteEntry {
                peer_id: peer_unpol.clone(),
                priority: 0,
            },
            RemoteEntry {
                peer_id: peer_lo.clone(),
                priority: prio_lo,
            },
        ];

        let p = plan(
            RequestId(req_bytes),
            &remotes,
            &policies,
            &BTreeSet::new(),
            None,
            now,
        );
        // Lower numeric priority is asked first; unpolicied peer is skipped with NoPolicy.
        prop_assert_eq!(p.order.clone(), vec![peer_lo.clone(), peer_hi.clone()]);
        prop_assert!(p.skipped.iter().any(|(id, r)| id == &peer_unpol && *r == SkipReason::NoPolicy));

        let mut search = Search::new(p, 1, true, now + 100);
        // Asking remotes before recording local answer must fail with LocalNotFirst.
        prop_assert_eq!(search.next(now), Err(SearchError::LocalNotFirst));

        search.record_local(Answer::NotFound).unwrap();
        prop_assert_eq!(search.next(now).unwrap(), Next::Ask(peer_lo.clone()));
        search
            .record_remote(&peer_lo, Answer::Found(BTreeSet::from([res_id])))
            .unwrap();
        prop_assert_eq!(search.next(now + 1).unwrap(), Next::Stop(StopReason::LimitReached));
    }
}

#[test]
fn b06_rejection_log_empty_chain_and_reason_classes_hold() {
    let log = RejectionLog::default();
    assert!(log.is_empty());
    assert_eq!(log.len(), 0);
    assert_eq!(log.head(), GENESIS);
    assert!(log.verify_chain().is_ok());
    assert!(!REASON_CLASSES.is_empty());
}
