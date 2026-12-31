//! Cross-module property-based tests for the `id-sync` relay gate, ingest
//! metrics, serving limits, and receive-budget backpressure pipeline
//! (`relay_gate`, `relay_ingest`, `receive_budget`, `serving_limits`, and
//! `chained_message`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use id_sync::relay_gate::{
    AllowlistFrontier, GateDecision, GateRefusal, MembershipFrontier, RelayGate,
};
use id_sync::relay_ingest::RelayIngestMetrics;
use id_sync::serving_limits::{
    OwnerAggregateLimits, ServingGate, ServingRefusal, ShareServingLimits, plan_fetch,
};
use proptest::prelude::*;

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes.fill(seed.wrapping_add(11));
    bytes[0] = seed;
    bytes[31] = seed.wrapping_mul(5).wrapping_add(13);
    SigningKey::from_bytes(&bytes)
}

fn make_relayed(origin: &SigningKey, group: &str, seq: u64, payload: Vec<u8>) -> RelayedMessage {
    let env = ChainedEnvelope::signed(
        origin,
        group,
        seq,
        Vec::new(),
        "durable",
        ChainedContent::Inline { bytes: payload },
        1_763_500_000_000u64.saturating_add(seq),
    )
    .expect("valid chained envelope signs");
    RelayedMessage::new(env)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_allowlist_relay_gate_forward_dedup_and_revoke(
        origin_seed in 1u8..=40u8,
        relay_seed in 41u8..=80u8,
        seq in 1u64..=1_000u64,
        payload in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let origin_key = key_from_seed(origin_seed);
        let relay_key = key_from_seed(relay_seed);
        let msg = make_relayed(&origin_key, "grp-alpha", seq, payload);
        let origin_id = msg.envelope.origin.clone();

        let mut frontier = AllowlistFrontier::new();
        prop_assert!(frontier.is_empty());
        prop_assert!(!frontier.is_authorized(&origin_id, "grp-alpha"));

        frontier.allow("grp-alpha", &origin_id);
        prop_assert_eq!(frontier.group_count(), 1);
        prop_assert_eq!(frontier.member_count("grp-alpha"), 1);
        prop_assert!(frontier.is_authorized(&origin_id, "grp-alpha"));

        let mut gate = RelayGate::new(&relay_key, frontier);

        // First delivery forwards and appends one signed hop.
        let first = gate.decide(&msg, 1_763_500_001_000);
        prop_assert!(first.is_forward());
        let forwarded = match first {
            GateDecision::Forward(m) => m,
            GateDecision::Refuse(r) => return Err(TestCaseError::fail(format!("unexpected refusal: {r}"))),
        };
        prop_assert_eq!(forwarded.hops.len(), 1);
        prop_assert_eq!(gate.forwarded(), 1);
        prop_assert_eq!(gate.dedupe_len(), 1);

        // Replaying the same message is refused as Duplicate.
        let second = gate.decide(&msg, 1_763_500_002_000);
        prop_assert_eq!(second.refusal(), Some(&GateRefusal::Duplicate));
        prop_assert_eq!(gate.forwarded(), 1);

        // Revoking the origin causes a fresh message from the same origin to be refused.
        prop_assert!(gate.frontier_mut().revoke("grp-alpha", &origin_id));
        prop_assert!(gate.frontier().is_empty());
        let next_msg = make_relayed(&origin_key, "grp-alpha", seq.saturating_add(1), vec![1, 2, 3]);
        let third = gate.decide(&next_msg, 1_763_500_003_000);
        prop_assert!(matches!(
            third.refusal(),
            Some(GateRefusal::NotAuthorized { .. })
        ), "expected NotAuthorized refusal");
    }

    #[test]
    fn prop_relay_gate_hop_cap_and_self_loop_refusal(
        origin_seed in 1u8..=20u8,
        max_hops in 1usize..=4usize,
    ) {
        let origin_key = key_from_seed(origin_seed);
        let mut msg = make_relayed(&origin_key, "grp-hops", 7, b"ping".to_vec());
        let origin_id = msg.envelope.origin.clone();

        // Forward across `max_hops` distinct relays.
        let mut first_gate_opt = None;
        for hop_idx in 0..max_hops {
            let relay_key = key_from_seed(50u8.wrapping_add(hop_idx as u8));
            let mut frontier = AllowlistFrontier::new();
            frontier.allow("grp-hops", &origin_id);
            let mut gate = RelayGate::with_max_hops(&relay_key, frontier, max_hops);
            let decision = gate.decide(&msg, 1_763_500_010_000 + hop_idx as u64);
            match decision {
                GateDecision::Forward(next) => msg = next,
                GateDecision::Refuse(r) => return Err(TestCaseError::fail(format!("hop {hop_idx} refused: {r}"))),
            }
            if hop_idx == 0 {
                first_gate_opt = Some(gate);
            }
        }
        prop_assert_eq!(msg.hops.len(), max_hops);

        // One more distinct relay with the same max_hops cap must refuse with CapReached.
        let extra_relay = key_from_seed(99);
        let mut extra_frontier = AllowlistFrontier::new();
        extra_frontier.allow("grp-hops", &origin_id);
        let mut extra_gate = RelayGate::with_max_hops(&extra_relay, extra_frontier, max_hops);
        let cap_decision = extra_gate.decide(&msg, 1_763_500_020_000);
        prop_assert_eq!(cap_decision.refusal(), Some(&GateRefusal::CapReached));

        // Sending back to the first relay with a higher cap triggers Duplicate or AlreadyInChain.
        if let Some(mut first_gate) = first_gate_opt {
            let loop_decision = first_gate.decide(&msg, 1_763_500_021_000);
            prop_assert!(!loop_decision.is_forward());
        }
    }

    #[test]
    fn prop_relay_ingest_metrics_rates_and_saturating_deltas(
        f1 in 0u64..=10_000u64,
        d1 in 0u64..=10_000u64,
        dec1 in 0u64..=10_000u64,
        b1 in 0u64..=10_000u64,
        g1 in 0u64..=10_000u64,
        f2 in 0u64..=10_000u64,
        d2 in 0u64..=10_000u64,
        dec2 in 0u64..=10_000u64,
        b2 in 0u64..=10_000u64,
        g2 in 0u64..=10_000u64,
    ) {
        let earlier = RelayIngestMetrics {
            forwarded: f1,
            duplicates: d1,
            decode_refused: dec1,
            boundary_refused: b1,
            gate_refused: g1,
        };
        let later = RelayIngestMetrics {
            forwarded: f1.saturating_add(f2),
            duplicates: d1.saturating_add(d2),
            decode_refused: dec1.saturating_add(dec2),
            boundary_refused: b1.saturating_add(b2),
            gate_refused: g1.saturating_add(g2),
        };

        prop_assert_eq!(later.total_refused(), later.decode_refused + later.boundary_refused + later.gate_refused);
        prop_assert_eq!(later.total_received(), later.forwarded + later.duplicates + later.total_refused());
        prop_assert_eq!(later.is_empty(), later.total_received() == 0);
        prop_assert!(later.acceptance_rate_bps() <= 10_000);
        prop_assert!(later.refusal_rate_bps() <= 10_000);
        prop_assert!(later.acceptance_rate_bps() + later.refusal_rate_bps() <= 10_000);

        let delta = later.delta_since(&earlier);
        prop_assert_eq!(delta.forwarded, f2);
        prop_assert_eq!(delta.duplicates, d2);
        prop_assert_eq!(delta.decode_refused, dec2);
        prop_assert_eq!(delta.boundary_refused, b2);
        prop_assert_eq!(delta.gate_refused, g2);

        // Reverse delta saturates to zero without underflow.
        let reverse = earlier.delta_since(&later);
        prop_assert!(reverse.is_empty());
    }

    #[test]
    fn prop_serving_limits_effective_clamping_and_plan_fetch_partition(
        owner_objs in 1u64..=50u64,
        owner_bytes in 1u64..=2_000u64,
        owner_rpm in 1u32..=120u32,
        ceil_objs in 1u64..=50u64,
        ceil_bytes in 1u64..=2_000u64,
        ceil_rpm in 1u32..=120u32,
        object_sizes in prop::collection::vec(0u64..=1_500u64, 0..=40),
    ) {
        let owner_tuned = ShareServingLimits {
            max_objects_per_fetch: owner_objs,
            max_bytes_per_fetch: owner_bytes,
            max_requests_per_minute: owner_rpm,
        };
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: ceil_objs,
            max_bytes_per_fetch: ceil_bytes,
            max_requests_per_minute: ceil_rpm,
        };
        let effective = ShareServingLimits::effective(Some(&owner_tuned), &ceilings);
        prop_assert!(effective.validate().is_ok());
        prop_assert!(effective.max_objects_per_fetch <= ceilings.max_objects_per_fetch);
        prop_assert!(effective.max_bytes_per_fetch <= ceilings.max_bytes_per_fetch);
        prop_assert!(effective.max_requests_per_minute <= ceilings.max_requests_per_minute);

        // Paginating from 0 using resume_from covers every object exactly once.
        let mut cursor = 0u64;
        let mut total_objs = 0u64;
        let mut total_bytes = 0u64;
        let mut steps = 0usize;
        loop {
            let page = plan_fetch(&object_sizes, cursor, &effective);
            prop_assert_eq!(page.start, cursor);
            prop_assert_eq!(page.end(), cursor.saturating_add(page.objects));
            total_objs = total_objs.saturating_add(page.objects);
            total_bytes = total_bytes.saturating_add(page.bytes);
            steps += 1;
            prop_assert!(steps <= object_sizes.len() + 1);
            match page.resume_from {
                Some(next) => {
                    prop_assert!(page.is_capped());
                    prop_assert!(!page.is_complete());
                    prop_assert!(next > cursor);
                    cursor = next;
                }
                None => {
                    prop_assert!(page.is_complete());
                    break;
                }
            }
        }
        prop_assert_eq!(total_objs, object_sizes.len() as u64);
        let expected_bytes: u64 = object_sizes.iter().copied().fold(0u64, u64::saturating_add);
        prop_assert_eq!(total_bytes, expected_bytes);
    }

    #[test]
    fn prop_serving_gate_into_receive_budget_and_headroom_metrics(
        object_sizes in prop::collection::vec(10u64..=300u64, 1..=12),
        recv_obj_cap in 1u64..=10u64,
        recv_byte_cap in 100u64..=2_000u64,
    ) {
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 10_000,
            max_bytes_per_window: 10_000_000,
            window_ms: 60_000,
            max_concurrent_fetches: 2,
        };
        prop_assert!(owner_limits.validate().is_ok());
        let share_limits = ShareServingLimits {
            max_objects_per_fetch: 3,
            max_bytes_per_fetch: 500,
            max_requests_per_minute: 60,
        };

        let mut gate = ServingGate::new(owner_limits);
        prop_assert!(gate.begin_owner_fetch("owner-1").is_ok());
        prop_assert_eq!(gate.owner_in_flight_count("owner-1"), 1);

        let page = gate
            .serve_fetch("owner-1", "share-1", "reader-1", &object_sizes, 0, &share_limits, 1_000)
            .expect("first fetch succeeds");
        gate.end_owner_fetch("owner-1");
        prop_assert_eq!(gate.owner_in_flight_count("owner-1"), 0);

        let mut budget = ReceiveBudget::new(recv_obj_cap, recv_byte_cap);
        let mut metrics = ReceiveHeadroomMetrics::new();

        match budget.accept_recorded(page.objects, page.bytes, &mut metrics) {
            Ok(()) => {
                prop_assert_eq!(budget.remaining_objects(), recv_obj_cap - page.objects);
                prop_assert_eq!(budget.remaining_bytes(), recv_byte_cap - page.bytes);
                prop_assert!(!metrics.has_recorded_events());
            }
            Err(pause) => {
                // On pause, remaining budget is completely untouched and the metric incremented.
                prop_assert_eq!(budget.remaining_objects(), recv_obj_cap);
                prop_assert_eq!(budget.remaining_bytes(), recv_byte_cap);
                prop_assert_eq!(metrics.total_pauses(), 1);
                prop_assert_eq!(metrics.total_events(), 1);
                prop_assert_eq!(metrics.receive_pause_count(pause), 1);
                match pause {
                    ReceivePause::ObjectLimit => prop_assert!(page.objects > recv_obj_cap),
                    ReceivePause::ByteLimit => prop_assert!(page.bytes > recv_byte_cap),
                }

                // Replenishing headroom allows the exact same page to be accepted.
                budget.replenish(page.objects, page.bytes);
                prop_assert!(budget.accept_recorded(page.objects, page.bytes, &mut metrics).is_ok());
            }
        }

        // Concurrency cap refuses once max_concurrent_fetches are in flight.
        prop_assert!(gate.begin_owner_fetch("owner-1").is_ok());
        prop_assert!(gate.begin_owner_fetch("owner-1").is_ok());
        prop_assert_eq!(
            gate.begin_owner_fetch("owner-1"),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );
    }
}
