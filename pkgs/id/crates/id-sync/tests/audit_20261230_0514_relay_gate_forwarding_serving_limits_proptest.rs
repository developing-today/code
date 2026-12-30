//! Property-based integration tests for `relay_gate`, `forwarding_sink`, and
//! `serving_limits` in `id-sync`.
//!
//! Covers `AllowlistFrontier` allow/revoke pruning, `RelayGate::decide` check
//! ordering (`InvalidEnvelope`, `NotAuthorized`, `Forward`, `Duplicate`,
//! `AlreadyInChain`, `CapReached`) and dedupe accounting, `ForwardingMetrics`
//! saturating deltas, `ShareServingLimits`/`OwnerAggregateLimits` validation
//! and ceiling clamping, and `plan_fetch` exact lossless snapshot partitioning.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::forwarding_sink::ForwardingMetrics;
use id_sync::relay_gate::{
    AllowlistFrontier, GateDecision, GateRefusal, MembershipFrontier as _, RelayGate,
};
use id_sync::serving_limits::{
    LimitsError, OwnerAggregateLimits, ShareServingLimits, plan_fetch,
};
use proptest::prelude::*;
use std::fmt::Write as _;

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn allowlist_frontier_allow_revoke_and_pruning_invariants(
        group in "[a-z0-9_-]{1,16}",
        origins in prop::collection::hash_set("[a-f0-9]{16}", 1..=8),
    ) {
        let mut frontier = AllowlistFrontier::new();
        prop_assert!(frontier.is_empty());
        prop_assert_eq!(frontier.group_count(), 0);
        prop_assert_eq!(frontier.member_count(&group), 0);

        for origin in &origins {
            frontier.allow(&group, origin);
            prop_assert!(frontier.is_authorized(origin, &group));
        }
        prop_assert!(!frontier.is_empty());
        prop_assert_eq!(frontier.group_count(), 1);
        prop_assert_eq!(frontier.member_count(&group), origins.len());

        // Revoking every member prunes the group entry back to empty.
        for origin in &origins {
            prop_assert!(frontier.revoke(&group, origin));
            prop_assert!(!frontier.is_authorized(origin, &group));
            prop_assert!(!frontier.revoke(&group, origin));
        }
        prop_assert!(frontier.is_empty());
        prop_assert_eq!(frontier.group_count(), 0);
        prop_assert_eq!(frontier.member_count(&group), 0);
    }

    #[test]
    fn relay_gate_decide_ordering_forward_dedupe_echo_and_cap(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        group in "[a-z0-9_-]{1,16}",
        payload in prop::collection::vec(any::<u8>(), 0..64),
        now in 1_000_u64..1_000_000_u64,
    ) {
        prop_assume!(origin_seed != relay_seed);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let origin_id = hex_encode(&origin_key.verifying_key().to_bytes());

        let env = ChainedEnvelope::signed(
            &origin_key,
            &group,
            1,
            vec![],
            "durable",
            ChainedContent::Inline { bytes: payload },
            now,
        )
        .unwrap();
        let expected_id = env.message_id().unwrap();
        let direct = RelayedMessage::new(env.clone());

        // 1. Unauthorized origin is refused before dedupe.
        let mut unauth_gate = RelayGate::new(&relay_key, AllowlistFrontier::new());
        let d_unauth = unauth_gate.decide(&direct, now + 1);
        prop_assert!(!d_unauth.is_forward());
        prop_assert_eq!(
            d_unauth.refusal().map(GateRefusal::code),
            Some("not_authorized")
        );
        prop_assert_eq!(unauth_gate.forwarded(), 0);

        // 2. Authorized gate forwards once, appends hop, preserves message_id.
        let mut frontier = AllowlistFrontier::new();
        frontier.allow(&group, &origin_id);
        let mut gate = RelayGate::with_dedupe_capacity(&relay_key, frontier.clone(), 4);
        let forwarded = match gate.decide(&direct, now + 2) {
            GateDecision::Forward(msg) => msg,
            GateDecision::Refuse(r) => return Err(TestCaseError::fail(format!("expected forward, got {r}"))),
        };
        prop_assert_eq!(forwarded.message_id().unwrap(), expected_id);
        prop_assert_eq!(forwarded.hops.len(), 1);
        let gate_relay = gate.relay_id();
        prop_assert_eq!(forwarded.hops[0].relay.as_str(), gate_relay.as_str());
        prop_assert_eq!(gate.forwarded(), 1);
        prop_assert_eq!(gate.dedupe_remaining(), 3);

        // 3. Redelivery of direct message is refused as Duplicate.
        let d_dup = gate.decide(&direct, now + 3);
        prop_assert_eq!(d_dup, GateDecision::Refuse(GateRefusal::Duplicate));

        // 4. Echo carrying this relay's own hop is refused as AlreadyInChain.
        let d_echo = gate.decide(&forwarded, now + 4);
        prop_assert_eq!(d_echo, GateDecision::Refuse(GateRefusal::AlreadyInChain));

        // 5. Tampered envelope is refused as InvalidEnvelope.
        let mut bad_env = env;
        bad_env.sequence = bad_env.sequence.wrapping_add(1);
        let d_bad = gate.decide(&RelayedMessage::new(bad_env), now + 5);
        prop_assert_eq!(
            d_bad.refusal().map(GateRefusal::code),
            Some("invalid_envelope")
        );

        // 6. Zero max_hops refuses as CapReached.
        let mut cap_gate = RelayGate::with_max_hops(&relay_key, frontier, 0);
        prop_assert_eq!(
            cap_gate.decide(&direct, now + 6),
            GateDecision::Refuse(GateRefusal::CapReached)
        );
    }

    #[test]
    fn forwarding_metrics_saturating_delta_and_empty_invariants(
        a0 in any::<u64>(),
        a1 in any::<u64>(),
        a2 in any::<u64>(),
        a3 in any::<u64>(),
        a4 in any::<u64>(),
        b0 in any::<u64>(),
        b1 in any::<u64>(),
        b2 in any::<u64>(),
        b3 in any::<u64>(),
        b4 in any::<u64>(),
    ) {
        let zero = ForwardingMetrics::default();
        prop_assert!(zero.is_empty());

        let m1 = ForwardingMetrics {
            local_delivered: a0,
            boundary_refused: a1,
            fanout_spawned: a2,
            fanout_delivered: a3,
            fanout_failed: a4,
        };
        let m2 = ForwardingMetrics {
            local_delivered: b0,
            boundary_refused: b1,
            fanout_spawned: b2,
            fanout_delivered: b3,
            fanout_failed: b4,
        };
        prop_assert!(m1.delta_since(&m1).is_empty());
        let d = m2.delta_since(&m1);
        prop_assert_eq!(d.local_delivered, b0.saturating_sub(a0));
        prop_assert_eq!(d.boundary_refused, b1.saturating_sub(a1));
        prop_assert_eq!(d.fanout_spawned, b2.saturating_sub(a2));
        prop_assert_eq!(d.fanout_delivered, b3.saturating_sub(a3));
        prop_assert_eq!(d.fanout_failed, b4.saturating_sub(a4));
    }

    #[test]
    fn serving_limits_clamping_and_zero_validation(
        owner_obj in 1_u64..100_000_u64,
        owner_bytes in 1_u64..1_000_000_u64,
        owner_rpm in 1_u32..1_000_u32,
        ceil_obj in 1_u64..100_000_u64,
        ceil_bytes in 1_u64..1_000_000_u64,
        ceil_rpm in 1_u32..1_000_u32,
    ) {
        let owner = ShareServingLimits {
            max_objects_per_fetch: owner_obj,
            max_bytes_per_fetch: owner_bytes,
            max_requests_per_minute: owner_rpm,
        };
        let ceiling = ShareServingLimits {
            max_objects_per_fetch: ceil_obj,
            max_bytes_per_fetch: ceil_bytes,
            max_requests_per_minute: ceil_rpm,
        };
        prop_assert!(owner.validate().is_ok());
        prop_assert!(ceiling.validate().is_ok());

        let eff = ShareServingLimits::effective(Some(&owner), &ceiling);
        prop_assert!(eff.max_objects_per_fetch <= ceiling.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= ceiling.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= ceiling.max_requests_per_minute);
        prop_assert!(eff.validate().is_ok());

        // Zero limits are refused by exact field name.
        let zero_obj = ShareServingLimits { max_objects_per_fetch: 0, ..owner };
        prop_assert_eq!(zero_obj.validate(), Err(LimitsError::Zero("max_objects_per_fetch")));

        let agg = OwnerAggregateLimits {
            max_objects_per_window: 0,
            max_bytes_per_window: 10,
            window_ms: 1000,
            max_concurrent_fetches: 1,
        };
        prop_assert_eq!(agg.validate(), Err(LimitsError::Zero("max_objects_per_window")));
    }

    #[test]
    fn plan_fetch_partitions_snapshot_exactly_without_dropping_oversized_objects(
        sizes in prop::collection::vec(0_u64..5_000_u64, 0..=40),
        max_objects in 1_u64..=10_u64,
        max_bytes in 1_u64..=2_000_u64,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 60,
        };

        let mut from = 0_u64;
        let mut total_objects = 0_u64;
        let mut total_bytes = 0_u64;
        let mut pages = 0_usize;

        loop {
            let page = plan_fetch(&sizes, from, &limits);
            prop_assert_eq!(page.start, from);
            prop_assert_eq!(page.is_capped(), page.resume_from.is_some());
            prop_assert_eq!(page.is_complete(), page.resume_from.is_none());

            if from < sizes.len() as u64 {
                // Every non-empty remaining cut serves at least one object.
                prop_assert!(page.objects >= 1);
                prop_assert!(page.objects <= max_objects);
                if page.objects > 1 {
                    prop_assert!(page.bytes <= max_bytes);
                }
            } else {
                prop_assert!(page.is_empty());
                prop_assert!(page.is_complete());
            }

            total_objects = total_objects.saturating_add(page.objects);
            total_bytes = total_bytes.saturating_add(page.bytes);
            pages += 1;
            prop_assert!(pages <= sizes.len() + 1);

            match page.resume_from {
                Some(next) => {
                    prop_assert_eq!(next, page.end());
                    prop_assert!(next > from);
                    from = next;
                }
                None => break,
            }
        }

        let expected_bytes: u64 = sizes.iter().copied().fold(0_u64, u64::saturating_add);
        prop_assert_eq!(total_objects, sizes.len() as u64);
        prop_assert_eq!(total_bytes, expected_bytes);
    }
}
