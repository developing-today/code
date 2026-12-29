#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based invariants for `protocol::ranked`,
//! `fanout_answer`, and `federation::slices::b21_result_dedup`.

use std::collections::BTreeSet;

use id_sync::fanout_answer::{Completeness, FanoutCollector, FanoutError, HopStatus};
use id_sync::federation::slices::b21_result_dedup::{
    DedupError, Registration, RequestCoordinator, ResultSet, ShortCircuit, reauthorize,
};
use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind};
use iroh_blobs::{BlobFormat, Hash, api::tags::TagInfo};
use proptest::prelude::*;

fn make_tag(name: &str, hash_byte: u8) -> TagInfo {
    TagInfo {
        name: name.into(),
        format: BlobFormat::Raw,
        hash: Hash::from_bytes([hash_byte; 32]),
    }
}

fn peer_key(seed: u8) -> [u8; 32] {
    [seed; 32]
}

proptest! {
    #[test]
    fn prop_ranked_window_bounds_and_fanout_completeness(
        names in prop::collection::vec("[a-z]{1,8}", 1..20),
        limit in 0_u32..12,
        use_last in any::<bool>(),
        prefer_name in any::<bool>(),
        at_a in 100_u64..1_200,
        at_b in 100_u64..1_200,
    ) {
        let deadline = 600_u64;

        // Window larger than MAX_FIND_ROWS must always be rejected.
        prop_assert!(
            RankedFind::new("a", prefer_name, Some(FindWindow::First(MAX_FIND_ROWS + 1)), &[])
                .is_err()
        );

        let window = if use_last {
            FindWindow::Last(limit)
        } else {
            FindWindow::First(limit)
        };
        let mut ranked_a = RankedFind::new("a", prefer_name, Some(window), &[]).unwrap();
        let mut ranked_b = RankedFind::new("a", prefer_name, Some(FindWindow::Count), &[]).unwrap();

        for (idx, name) in names.iter().enumerate() {
            let hb = u8::try_from(idx % 250).unwrap_or(1);
            ranked_a.push(make_tag(name, hb)).unwrap();
            ranked_b.push(make_tag(name, hb)).unwrap();
        }

        let (total_a, rows_a) = ranked_a.finish();
        let (total_b, rows_b) = ranked_b.finish();
        prop_assert_eq!(total_a, total_b);
        prop_assert!(rows_b.is_empty());
        prop_assert!(rows_a.len() <= limit as usize);

        let result_names_a: Vec<String> = rows_a.iter().map(|m| m.name.clone()).collect();
        let mut collector = FanoutCollector::new(
            "origin".to_owned(),
            vec!["local-hit".to_owned()],
            50,
            deadline,
        );
        collector.plan("peer-a", vec!["origin".to_owned(), "peer-a".to_owned()]).unwrap();
        collector.plan("peer-b", vec!["origin".to_owned(), "peer-b".to_owned()]).unwrap();

        collector
            .record_answer("peer-a", result_names_a.clone(), "sig-a".to_owned(), None, at_a)
            .unwrap();
        collector
            .record_answer("peer-b", Vec::new(), "sig-b".to_owned(), None, at_b)
            .unwrap();

        let answer = collector.finish();
        let a_on_time = at_a < deadline;
        let b_on_time = at_b < deadline;

        if a_on_time && b_on_time {
            prop_assert_eq!(answer.completeness, Some(Completeness::Complete));
            prop_assert!(answer.unanswered_peers.is_empty());
            prop_assert_eq!(answer.results.len(), 1 + result_names_a.len());
        } else {
            prop_assert_eq!(answer.completeness, Some(Completeness::Partial));
            if !a_on_time {
                prop_assert!(answer.unanswered_peers.contains(&"peer-a".to_owned()));
                prop_assert_eq!(answer.provenance[1].status, HopStatus::Timeout);
            }
            if !b_on_time {
                prop_assert!(answer.unanswered_peers.contains(&"peer-b".to_owned()));
                prop_assert_eq!(answer.provenance[2].status, HopStatus::Timeout);
            }
        }
    }

    #[test]
    fn prop_fanout_to_b21_result_set_order_independent_digest(
        items in prop::collection::vec((1_u8..40, 1_u8..40, 1_u8..5), 1..16),
    ) {
        let mut forward = ResultSet::new();
        let mut reverse = ResultSet::new();

        // Deduplicate by (result_id) body mapping so both orders observe consistent bodies.
        let mut expected_body = std::collections::BTreeMap::<[u8; 32], [u8; 32]>::new();
        let mut normalized = Vec::new();
        for (id_b, body_b, peer_b) in items {
            let rid = [id_b; 32];
            let body = *expected_body.entry(rid).or_insert([body_b; 32]);
            let peer = peer_key(peer_b);
            let proof = vec![peer_b, id_b];
            normalized.push((rid, body, peer, proof));
        }

        for (rid, body, peer, proof) in &normalized {
            let reg = forward.register(*rid, *body, *peer, proof.clone());
            prop_assert!(matches!(reg, Registration::New | Registration::Merged));
        }
        for (rid, body, peer, proof) in normalized.iter().rev() {
            let reg = reverse.register(*rid, *body, *peer, proof.clone());
            prop_assert!(matches!(reg, Registration::New | Registration::Merged));
        }

        prop_assert_eq!(forward.len(), reverse.len());
        prop_assert_eq!(forward.digest(), reverse.digest());

        // Offering a conflicting body digest for an existing result_id must not alter the set.
        if let Some((rid, body, peer, _)) = normalized.first() {
            let before_digest = forward.digest();
            let mut bad_body = *body;
            bad_body[0] ^= 0xFF;
            let conflict = forward.register(*rid, bad_body, *peer, vec![9, 9]);
            prop_assert_eq!(conflict, Registration::ConflictingBody);
            prop_assert_eq!(forward.digest(), before_digest);
        }
    }

    #[test]
    fn prop_coordinator_short_circuit_and_reauthorization_gate(
        req_seed in 1_u8..200,
        res_seed in 1_u8..200,
        alt_res_seed in 1_u8..200,
        responder_a in 1_u8..100,
        responder_b in 101_u8..200,
        now in 10_u64..1_000,
        ttl in 5_u64..500,
    ) {
        let req = [req_seed; 32];
        let res = [res_seed; 32];
        let alt_res = [alt_res_seed.wrapping_add(1); 32];
        let expires_at = now + ttl;

        let mut coord = RequestCoordinator::new(4);
        prop_assert_eq!(
            coord.observe(req, res, expires_at, now),
            ShortCircuit::NewWork { reservation: res }
        );

        // Duplicate while in-flight attaches under the original reservation.
        prop_assert_eq!(
            coord.observe(req, alt_res, expires_at, now),
            ShortCircuit::Attached {
                reservation: res,
                attachments: 1,
            }
        );

        let mut results = ResultSet::new();
        let peer_a = peer_key(responder_a);
        let peer_b = peer_key(responder_b);
        results.register([1; 32], [2; 32], peer_a, vec![1]);
        results.register([1; 32], [2; 32], peer_b, vec![2]);

        // Wrong reservation is rejected.
        if alt_res != res {
            prop_assert_eq!(
                coord.complete(req, alt_res, results.clone()),
                Err(DedupError::ReservationMismatch)
            );
        }

        prop_assert!(coord.complete(req, res, results.clone()).is_ok());
        // Idempotent completion succeeds.
        prop_assert!(coord.complete(req, res, results.clone()).is_ok());
        // Conflicting completion fails.
        let mut other = ResultSet::new();
        other.register([9; 32], [9; 32], peer_a, vec![9]);
        prop_assert_eq!(
            coord.complete(req, res, other),
            Err(DedupError::OutcomeConflict)
        );

        // Reauthorization allows only when every provenance responder is permitted.
        let cached = coord.observe(req, res, expires_at, now);
        prop_assert!(reauthorize(&results, |p| *p == peer_a || *p == peer_b));
        prop_assert!(!reauthorize(&results, |p| *p == peer_a));
        prop_assert_eq!(
            cached.clone().reauthorized(|p| *p == peer_a),
            ShortCircuit::ReauthorizationDenied
        );
        prop_assert_eq!(
            cached.reauthorized(|p| *p == peer_a || *p == peer_b),
            ShortCircuit::Cached { results }
        );

        // Evicting results before expiry yields ResultEvicted without rerunning work.
        prop_assert!(coord.evict_results(&req, now));
        prop_assert_eq!(
            coord.observe(req, alt_res, expires_at, now),
            ShortCircuit::ResultEvicted { reservation: res }
        );

        // At/after expiry, observe returns Expired and prune reclaims the item.
        prop_assert_eq!(
            coord.observe(req, res, expires_at, expires_at),
            ShortCircuit::Expired
        );
        prop_assert_eq!(coord.prune(expires_at), 1);
        prop_assert!(coord.is_empty());
    }

    #[test]
    fn prop_fanout_policy_exclusions_and_error_guards(
        peer_count in 1_usize..6,
        stop_at_limit in any::<bool>(),
    ) {
        let mut collector = FanoutCollector::<String>::new("origin".to_owned(), Vec::new(), 10, 500);
        let mut planned = BTreeSet::new();
        for idx in 0..peer_count {
            let name = format!("peer-{idx}");
            collector.plan(&name, vec!["origin".to_owned(), name.clone()]).unwrap();
            planned.insert(name);
        }

        // Duplicate planning is rejected.
        prop_assert_eq!(
            collector.plan("peer-0", vec!["origin".to_owned(), "peer-0".to_owned()]),
            Err(FanoutError::DuplicatePeer("peer-0".to_owned()))
        );
        // Answered/Empty cannot be recorded via record_status.
        prop_assert_eq!(
            collector.record_status("peer-0", HopStatus::Answered, 20),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        );
        prop_assert_eq!(
            collector.record_status("peer-0", HopStatus::Empty, 20),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Empty))
        );

        // Policy exclusions never make the answer partial.
        collector.record_status("peer-0", HopStatus::Ineligible, 20).unwrap();
        if peer_count > 1 {
            collector.record_status("peer-1", HopStatus::NotPermitted, 25).unwrap();
        }

        let answer = if stop_at_limit {
            collector.finish_at_limit()
        } else {
            collector.finish()
        };

        if stop_at_limit || peer_count <= 2 {
            prop_assert_eq!(answer.completeness, Some(Completeness::Complete));
            prop_assert!(answer.unanswered_peers.is_empty());
        } else {
            prop_assert_eq!(answer.completeness, Some(Completeness::Partial));
            prop_assert_eq!(answer.unanswered_peers.len(), peer_count - 2);
        }
    }
}
