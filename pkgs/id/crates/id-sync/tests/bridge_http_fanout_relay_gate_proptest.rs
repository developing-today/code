#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based integration tests covering `bridge_http`, `fanout_answer`,
//! and `relay_gate` in `id-sync`.

use ed25519_dalek::SigningKey;
use id_sync::bridge_http::{
    B02_SNAPSHOT_MAX_TTL_MS, B02SnapshotPublisher, HttpResponse, b02_snapshot_wire,
};
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::fanout_answer::{Completeness, FanoutCollector, FanoutError, HopStatus};
use id_sync::federation::slices::b02_key_revocation::{
    RevocationReason, RevocationRecord, RevocationSubject,
};
use id_sync::relay_gate::{AllowlistFrontier, GateDecision, GateRefusal, MembershipFrontier, RelayGate};
use proptest::prelude::*;

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn hop_status_strategy() -> impl Strategy<Value = HopStatus> {
    prop_oneof![
        Just(HopStatus::Answered),
        Just(HopStatus::Empty),
        Just(HopStatus::NotPermitted),
        Just(HopStatus::Ineligible),
        Just(HopStatus::Timeout),
        Just(HopStatus::Unavailable),
        Just(HopStatus::Refused),
        Just(HopStatus::BudgetExhausted),
        Just(HopStatus::ResultEvicted),
    ]
}

fn non_answer_status_strategy() -> impl Strategy<Value = HopStatus> {
    prop_oneof![
        Just(HopStatus::NotPermitted),
        Just(HopStatus::Ineligible),
        Just(HopStatus::Timeout),
        Just(HopStatus::Unavailable),
        Just(HopStatus::Refused),
        Just(HopStatus::BudgetExhausted),
        Just(HopStatus::ResultEvicted),
    ]
}

fn make_revocation(id: String, key_bytes: [u8; 32], effective_at: u64) -> RevocationRecord {
    RevocationRecord {
        record_id: id,
        subject: RevocationSubject::Key(key_bytes),
        reason: RevocationReason::KeyCompromise,
        effective_at,
        expires_at: None,
        issuer: "issuer-test".to_owned(),
        evidence_hash: [0xAB; 32],
    }
}

proptest! {
    #[test]
    fn hop_status_forms_exact_three_way_partition(status in hop_status_strategy()) {
        let flags = [
            status.is_answer(),
            status.is_policy_exclusion(),
            status.leaves_partial(),
        ];
        let true_count = flags.into_iter().filter(|&b| b).count();
        prop_assert_eq!(true_count, 1);
    }

    #[test]
    fn fanout_collector_local_only_is_v1_compatible(
        local_results in proptest::collection::vec(any::<u32>(), 0..16),
        local_at in 1_u64..100_000,
        deadline in 100_001_u64..200_000,
    ) {
        let collector = FanoutCollector::new("local".to_owned(), local_results.clone(), local_at, deadline);
        let answer = collector.finish();
        prop_assert_eq!(answer.results, local_results);
        prop_assert_eq!(answer.completeness, None);
        prop_assert!(answer.provenance.is_empty());
        prop_assert!(answer.unanswered_peers.is_empty());
    }

    #[test]
    fn fanout_collector_completeness_and_deadline_invariants(
        local_results in proptest::collection::vec(0_u32..1000, 0..4),
        deadline in 10_000_u64..50_000,
        outcomes in proptest::collection::vec(
            (0_u8..4, non_answer_status_strategy(), proptest::collection::vec(0_u32..1000, 0..3)),
            1..8,
        ),
        at_limit in any::<bool>(),
    ) {
        let mut collector = FanoutCollector::new("local".to_owned(), local_results.clone(), 1_000, deadline);
        for i in 0..outcomes.len() {
            let peer = format!("peer-{i}");
            collector.plan(&peer, vec!["local".to_owned(), peer.clone()]).unwrap();
        }
        // Duplicate peer plan must fail closed.
        prop_assert_eq!(
            collector.plan("peer-0", vec!["local".to_owned()]),
            Err(FanoutError::DuplicatePeer("peer-0".to_owned()))
        );
        // record_status rejects Answered and Empty.
        prop_assert_eq!(
            collector.record_status("peer-0", HopStatus::Answered, 1_500),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        );
        prop_assert_eq!(
            collector.record_status("peer-0", HopStatus::Empty, 1_500),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Empty))
        );

        let mut expected_results = local_results;
        for (i, (mode, status, res_vec)) in outcomes.iter().enumerate() {
            let peer = format!("peer-{i}");
            match mode {
                0 => {
                    // On-time answer (at < deadline)
                    collector
                        .record_answer(&peer, res_vec.clone(), format!("sig-{i}"), None, deadline - 1)
                        .unwrap();
                    expected_results.extend_from_slice(res_vec);
                }
                1 => {
                    // Late answer (at >= deadline) -> coerced to Timeout, results dropped.
                    collector
                        .record_answer(&peer, res_vec.clone(), format!("sig-{i}"), None, deadline)
                        .unwrap();
                }
                2 => {
                    // Explicit non-answer status.
                    collector.record_status(&peer, *status, deadline - 5).unwrap();
                }
                _ => {
                    // Unrecorded remote.
                }
            }
        }

        let answer = if at_limit {
            collector.finish_at_limit()
        } else {
            collector.finish()
        };

        prop_assert_eq!(answer.results, expected_results);
        let expected_completeness = if answer.unanswered_peers.is_empty() {
            Completeness::Complete
        } else {
            Completeness::Partial
        };
        prop_assert_eq!(answer.completeness, Some(expected_completeness));

        // Provenance starts at hop 0 (local) and increments strictly by 1.
        prop_assert_eq!(answer.provenance[0].hop_index, 0);
        prop_assert_eq!(&answer.provenance[0].peer_id, "local");
        for (idx, entry) in answer.provenance.iter().enumerate() {
            prop_assert_eq!(entry.hop_index, idx as u32);
        }
    }

    #[test]
    fn relay_gate_enforces_auth_dedupe_loop_tamper_and_hop_cap(
        origin_seed in any::<[u8; 32]>(),
        relay1_seed in any::<[u8; 32]>(),
        relay2_seed in any::<[u8; 32]>(),
        group in "[a-z][a-z0-9-]{1,16}",
        seq in 0_u64..10_000,
        body in proptest::collection::vec(any::<u8>(), 1..128),
    ) {
        prop_assume!(relay1_seed != relay2_seed);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay1_key = SigningKey::from_bytes(&relay1_seed);
        let relay2_key = SigningKey::from_bytes(&relay2_seed);
        let origin_id = hex_lower(&origin_key.verifying_key().to_bytes());

        let env = ChainedEnvelope::signed(
            &origin_key,
            &group,
            seq,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: body.clone() },
            1_000,
        )
        .unwrap();
        let msg = RelayedMessage::new(env.clone());
        let msg_id = msg.message_id().unwrap();

        // Empty frontier refuses as NotAuthorized.
        let mut unauth_gate = RelayGate::new(&relay1_key, AllowlistFrontier::new());
        prop_assert!(matches!(
            unauth_gate.decide(&msg, 2_000),
            GateDecision::Refuse(GateRefusal::NotAuthorized { .. })
        ), "expected NotAuthorized");
        prop_assert_eq!(unauth_gate.forwarded(), 0);

        // Authorized frontier forwards once, dedupes redelivery, detects echo loop.
        let mut frontier = AllowlistFrontier::new();
        frontier.allow(&group, &origin_id);
        prop_assert!(frontier.is_authorized(&origin_id, &group));

        let mut gate1 = RelayGate::with_max_hops(&relay1_key, frontier.clone(), 1);
        let forwarded = match gate1.decide(&msg, 2_000) {
            GateDecision::Forward(out) => out,
            other => prop_assert!(false, "expected Forward, got {other:?}"),
        };
        prop_assert_eq!(forwarded.message_id().unwrap(), msg_id);
        prop_assert_eq!(forwarded.envelope, env);
        prop_assert_eq!(forwarded.hops.len(), 1);
        prop_assert_eq!(gate1.forwarded(), 1);

        // Redelivery of original inbound -> Duplicate.
        prop_assert_eq!(gate1.decide(&msg, 2_001), GateDecision::Refuse(GateRefusal::Duplicate));
        prop_assert_eq!(gate1.forwarded(), 1);

        // Echo carrying our own hop -> AlreadyInChain (with max_hops > 1 so chain check passes).
        let mut gate1_wide = RelayGate::with_max_hops(&relay1_key, frontier.clone(), 4);
        prop_assert_eq!(
            gate1_wide.decide(&forwarded, 2_002),
            GateDecision::Refuse(GateRefusal::AlreadyInChain)
        );

        // Second relay with max_hops = 1 refuses at CapReached.
        let mut gate2_capped = RelayGate::with_max_hops(&relay2_key, frontier.clone(), 1);
        prop_assert_eq!(
            gate2_capped.decide(&forwarded, 2_003),
            GateDecision::Refuse(GateRefusal::CapReached)
        );

        // Tampered envelope content fails closed as InvalidEnvelope.
        let mut tampered_env = forwarded.envelope.clone();
        let mut bad_body = body;
        bad_body[0] ^= 0xFF;
        tampered_env.content = ChainedContent::Inline { bytes: bad_body };
        let mut gate2_fresh = RelayGate::new(&relay2_key, frontier);
        prop_assert!(matches!(
            gate2_fresh.decide(&RelayedMessage::new(tampered_env), 2_004),
            GateDecision::Refuse(GateRefusal::InvalidEnvelope(_))
        ));
    }

    #[test]
    fn bridge_http_header_lookup_and_b02_snapshot_wire_invariants(
        binding_id in "[a-z0-9-]{1,24}",
        seq in 1_u64..100_000,
        issued_at_ms in 1_000_u64..1_000_000_000,
        ttl_ms in 1_u64..=B02_SNAPSHOT_MAX_TTL_MS,
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        header_val in "[a-zA-Z0-9_-]{1,32}",
    ) {
        // Case-insensitive HttpResponse::header lookup.
        let resp = HttpResponse {
            status: 200,
            headers: vec![("X-Custom-Bridge-Header".to_owned(), header_val.clone())],
            body: Vec::new(),
        };
        prop_assert_eq!(resp.header("x-custom-bridge-header"), Some(header_val.as_str()));
        prop_assert_eq!(resp.header("X-CUSTOM-BRIDGE-HEADER"), Some(header_val.as_str()));
        prop_assert_eq!(resp.header("x-missing"), None);

        // B02SnapshotPublisher TTL bounds.
        prop_assert!(B02SnapshotPublisher::new(ttl_ms).is_ok());
        prop_assert!(B02SnapshotPublisher::new(0).is_err());
        prop_assert!(B02SnapshotPublisher::new(B02_SNAPSHOT_MAX_TTL_MS + 1).is_err());

        // b02_snapshot_wire is deterministic regardless of input record order.
        let rec_a = make_revocation("rev-a".to_owned(), key_a, issued_at_ms);
        let rec_b = make_revocation("rev-b".to_owned(), key_b, issued_at_ms);
        let expires_at_ms = issued_at_ms + ttl_ms;
        let wire_ab = b02_snapshot_wire(&binding_id, &[rec_a.clone(), rec_b.clone()], seq, issued_at_ms, expires_at_ms).unwrap();
        let wire_ba = b02_snapshot_wire(&binding_id, &[rec_b, rec_a], seq, issued_at_ms, expires_at_ms).unwrap();
        prop_assert_eq!(wire_ab, wire_ba);

        // Invalid sequence, inverted expiry, and over-TTL fail closed.
        prop_assert!(b02_snapshot_wire(&binding_id, &[], 0, issued_at_ms, expires_at_ms).is_err());
        prop_assert!(b02_snapshot_wire(&binding_id, &[], seq, issued_at_ms, issued_at_ms).is_err());
        prop_assert!(
            b02_snapshot_wire(
                &binding_id,
                &[],
                seq,
                issued_at_ms,
                issued_at_ms + B02_SNAPSHOT_MAX_TTL_MS + 1
            )
            .is_err()
        );
    }
}
