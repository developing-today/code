//! Audit property-based tests for `relay_gate` and `snapshot_serving`
//! (Run 63, `20261224-193934`, Refs #4406, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::relay_gate::{
    AllowlistFrontier, GateDecision, GateRefusal, MembershipFrontier, RelayGate,
};
use id_sync::serving_limits::{OwnerAggregateLimits, ServingRefusal, ShareServingLimits};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};
use proptest::prelude::*;

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn relay_gate_allowlist_forward_dedupe_echo_and_cap_invariants(
        origin_seed in prop::array::uniform32(any::<u8>()),
        relay_seed in prop::array::uniform32(any::<u8>()),
        seq in 0_u64..1_000,
        payload in prop::collection::vec(any::<u8>(), 0..64),
        received_at in 1_000_u64..1_000_000,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let origin_id = hex_lower(&origin_key.verifying_key().to_bytes());

        let env = ChainedEnvelope::signed(
            &origin_key,
            "grp-audit",
            seq,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: payload },
            received_at,
        )
        .unwrap();
        let inbound = RelayedMessage::new(env);
        let expected_id = inbound.message_id().unwrap();

        // Empty AllowlistFrontier refuses unauthorized origin without mutating dedupe state.
        let mut empty_gate = RelayGate::new(&relay_key, AllowlistFrontier::new());
        prop_assert!(empty_gate.frontier().is_empty());
        let refused = empty_gate.decide(&inbound, received_at);
        prop_assert!(!refused.is_forward());
        prop_assert_eq!(refused.refusal().map(GateRefusal::code), Some("not_authorized"));
        prop_assert_eq!(empty_gate.forwarded(), 0);
        prop_assert_eq!(empty_gate.dedupe_len(), 0);

        // Allow + revoke lifecycle on AllowlistFrontier.
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("grp-audit", &origin_id);
        prop_assert_eq!(frontier.group_count(), 1);
        prop_assert_eq!(frontier.member_count("grp-audit"), 1);
        prop_assert!(frontier.is_authorized(&origin_id, "grp-audit"));
        prop_assert!(frontier.revoke("grp-audit", &origin_id));
        prop_assert!(frontier.is_empty());
        prop_assert!(!frontier.revoke("grp-audit", &origin_id));

        // Re-allow and verify forward -> echo (AlreadyInChain) -> redelivery (Duplicate).
        frontier.allow("grp-audit", &origin_id);
        let mut gate = RelayGate::with_dedupe_capacity(&relay_key, frontier.clone(), 8);
        prop_assert_eq!(gate.dedupe_capacity(), 8);
        let forwarded = match gate.decide(&inbound, received_at) {
            GateDecision::Forward(msg) => msg,
            other => {
                prop_assert!(false, "expected Forward, got {other:?}");
                unreachable!()
            }
        };
        prop_assert_eq!(forwarded.message_id().unwrap(), expected_id);
        prop_assert_eq!(forwarded.hops.len(), 1);
        let gate_relay = gate.relay_id();
        prop_assert_eq!(forwarded.hops[0].relay.as_str(), gate_relay.as_str());
        prop_assert_eq!(gate.forwarded(), 1);
        prop_assert_eq!(gate.dedupe_remaining_capacity(), 7);

        // Echo carrying our own hop must refuse with AlreadyInChain.
        let echo = gate.decide(&forwarded, received_at.saturating_add(1));
        prop_assert_eq!(echo.refusal().map(GateRefusal::code), Some("already_in_chain"));

        // Re-delivering original inbound must refuse with Duplicate.
        let dup = gate.decide(&inbound, received_at.saturating_add(2));
        prop_assert_eq!(dup.refusal().map(GateRefusal::code), Some("duplicate"));

        // Zero-hop cap gate must refuse with CapReached.
        let mut capped_gate = RelayGate::with_max_hops(&relay_key, frontier, 0);
        prop_assert_eq!(capped_gate.max_hops(), 0);
        let capped = capped_gate.decide(&inbound, received_at);
        prop_assert_eq!(capped.refusal().map(GateRefusal::code), Some("cap_reached"));
    }

    #[test]
    fn snapshot_serving_partitions_snapshot_exactly_and_enforces_clamping_and_concurrency(
        sizes in prop::collection::vec(1_usize..48, 0..24),
        max_objs in 1_u64..8,
        max_bytes in 16_u64..256,
        tuned_objs in 1_u64..16,
        tuned_bytes in 16_u64..512,
        max_conc in 1_u32..5,
    ) {
        let snapshot: Vec<Vec<u8>> = sizes
            .iter()
            .enumerate()
            .map(|(i, &len)| vec![u8::try_from((i + 1) % 251).unwrap_or(1); len])
            .collect();

        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 10_000,
            max_bytes_per_window: 10_000_000,
            window_ms: 60_000,
            max_concurrent_fetches: max_conc,
        };
        let platform = ShareServingLimits {
            max_objects_per_fetch: max_objs,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 1_000,
        };
        let tuned = ShareServingLimits {
            max_objects_per_fetch: tuned_objs,
            max_bytes_per_fetch: tuned_bytes,
            max_requests_per_minute: 2_000,
        };

        let mut serving = SnapshotServing::new(owner_limits, platform);
        prop_assert_eq!(serving.platform_ceilings(), &platform);

        let ctx = SnapshotReadContext {
            owner: "owner-audit",
            share: "share-audit",
            reader: "reader-audit",
            owner_tuned_limits: Some(&tuned),
            now_ms: 10_000,
        };
        let eff = serving.effective_limits(&ctx);
        prop_assert!(eff.max_objects_per_fetch <= platform.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= platform.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= platform.max_requests_per_minute);

        // Full pagination from 0 must partition snapshot exactly in order.
        let mut rebuilt: Vec<Vec<u8>> = Vec::new();
        let mut cursor = 0_u64;
        for _ in 0..=snapshot.len() {
            let page = serving.serve_page(&ctx, &snapshot, cursor).unwrap();
            prop_assert_eq!(page.fetch.start, cursor);
            prop_assert_eq!(page.is_complete(), !page.is_capped());
            prop_assert_eq!(page.is_empty(), page.len() == 0);
            rebuilt.extend(page.objects.iter().cloned());
            match page.resume_from() {
                Some(next) => {
                    prop_assert!(next > cursor);
                    cursor = next;
                }
                None => break,
            }
        }
        prop_assert_eq!(&rebuilt, &snapshot);

        // Out-of-bounds resume cursor returns an empty complete page cleanly.
        let tail_cursor = u64::try_from(snapshot.len()).unwrap_or(u64::MAX).saturating_add(5);
        let empty_page = serving.serve_page(&ctx, &snapshot, tail_cursor).unwrap();
        prop_assert!(empty_page.is_empty());
        prop_assert!(empty_page.is_complete());

        // Concurrency ceiling enforcement and release.
        for _ in 0..max_conc {
            serving.begin_owner_fetch("owner-audit").unwrap();
        }
        prop_assert!(matches!(
            serving.begin_owner_fetch("owner-audit"),
            Err(ServingRefusal::OwnerConcurrencyExceeded { .. })
        ), "expected Err(ServingRefusal::OwnerConcurrencyExceeded)");
        for _ in 0..max_conc {
            serving.end_owner_fetch("owner-audit");
        }
        serving.prune(100_000);
        serving.begin_owner_fetch("owner-audit").unwrap();
        serving.end_owner_fetch("owner-audit");
    }
}
