#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based tests for `relay_gate`, `relay_ingest`, and
//! `announcement_relay` (`#4406`, `#20785`).
//!
//! Covers:
//! - `relay_gate`: `RelayGate::decide` totality and validate-before-forward
//!   invariants (`Forward`, `NotAuthorized`, `Duplicate`, `AlreadyInChain`,
//!   `CapReached`), message-ID invariance across hops, and bounded dedupe
//!   eviction (`with_dedupe_limit`).
//! - `relay_ingest`: `CHAINED_RELAY_ALPN` contract and `ChainedRelayProtocol`
//!   initial metrics / boundary-gate state.
//! - `announcement_relay`: `RelaySinks::new` URL validation and trailing-slash
//!   normalization, `DEVELOPING_TODAY_RELAY` acceptance, and `PublishReport`
//!   `succeeded()` / `contested()` aggregation semantics.

use ed25519_dalek::SigningKey;
use id_sync::announcement_relay::{
    DEVELOPING_TODAY_RELAY, PublishReport, RelaySinks, SinkOutcome,
};
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::relay_gate::{AllowlistFrontier, GateDecision, GateRefusal, RelayGate};
use id_sync::relay_ingest::{CHAINED_RELAY_ALPN, ChainedRelayProtocol};
use proptest::prelude::*;

fn safe_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,15}"
}

fn sink_outcome_strategy() -> impl Strategy<Value = SinkOutcome> {
    prop_oneof![
        Just(SinkOutcome::Accepted),
        Just(SinkOutcome::Stale),
        (400u16..599, "[a-z]{1,12}").prop_map(|(status, message)| SinkOutcome::Refused {
            status,
            message,
        }),
        "[a-z]{1,12}".prop_map(|error| SinkOutcome::Unreachable { error }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn relay_gate_enforces_authorization_dedupe_loop_and_hop_cap(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        group in safe_name_strategy(),
        other_group in safe_name_strategy(),
        class in safe_name_strategy(),
        body in prop::collection::vec(any::<u8>(), 1..128),
        seq in 1u64..10_000,
        at in 1_000u64..100_000,
    ) {
        prop_assume!(group != other_group);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);

        let env = ChainedEnvelope::signed(
            &origin_key,
            &group,
            seq,
            Vec::new(),
            &class,
            ChainedContent::Inline { bytes: body },
            at,
        )
        .unwrap();
        let expected_id = env.message_id().unwrap();
        let relayed = RelayedMessage::new(env.clone());

        // Unauthorized origin/group must be refused without mutating counters.
        let mut denied_frontier = AllowlistFrontier::new();
        denied_frontier.allow(&other_group, &env.origin);
        let mut denied_gate = RelayGate::new(&relay_key, denied_frontier);
        prop_assert!(matches!(
            denied_gate.decide(&relayed, at + 1),
            GateDecision::Refuse(GateRefusal::NotAuthorized { .. })
        ), "expected Refuse");
        prop_assert_eq!(denied_gate.forwarded(), 0);
        prop_assert_eq!(denied_gate.dedupe_len(), 0);

        // Authorized origin/group is forwarded once with message ID preserved.
        let mut ok_frontier = AllowlistFrontier::new();
        ok_frontier.allow(&group, &env.origin);
        let mut gate = RelayGate::new(&relay_key, ok_frontier.clone());
        let forwarded_msg = match gate.decide(&relayed, at + 1) {
            GateDecision::Forward(m) => m,
            GateDecision::Refuse(r) => {
                prop_assert!(false, "expected Forward, got Refuse({r:?})");
                unreachable!();
            }
        };
        prop_assert_eq!(forwarded_msg.message_id().unwrap(), expected_id);
        prop_assert_eq!(gate.forwarded(), 1);
        prop_assert_eq!(gate.dedupe_len(), 1);

        // Resubmitting the same message is refused as Duplicate.
        prop_assert_eq!(
            gate.decide(&relayed, at + 2),
            GateDecision::Refuse(GateRefusal::Duplicate)
        );

        // Feeding back a message that already contains this relay's hop is refused.
        let mut fresh_gate = RelayGate::new(&relay_key, ok_frontier.clone());
        prop_assert_eq!(
            fresh_gate.decide(&forwarded_msg, at + 3),
            GateDecision::Refuse(GateRefusal::AlreadyInChain)
        );

        // A gate with max_hops == 0 refuses with CapReached.
        let mut zero_cap_gate = RelayGate::with_max_hops(&relay_key, ok_frontier, 0);
        prop_assert_eq!(
            zero_cap_gate.decide(&relayed, at + 1),
            GateDecision::Refuse(GateRefusal::CapReached)
        );
    }

    #[test]
    fn relay_gate_bounded_dedupe_evicts_monotonically(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        group in safe_name_strategy(),
        cap in 1usize..6,
        extra in 1usize..5,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let sample_env = ChainedEnvelope::signed(
            &origin_key,
            &group,
            0,
            Vec::new(),
            "chat",
            ChainedContent::Inline { bytes: vec![1] },
            1_000,
        )
        .unwrap();

        let mut frontier = AllowlistFrontier::new();
        frontier.allow(&group, &sample_env.origin);
        let mut gate = RelayGate::new(&relay_key, frontier).with_dedupe_limit(cap);
        prop_assert_eq!(gate.dedupe_capacity(), cap);

        let total = cap + extra;
        let mut prev_evicted = 0u64;
        for i in 0..total {
            let env = ChainedEnvelope::signed(
                &origin_key,
                &group,
                (i as u64) + 1,
                Vec::new(),
                "chat",
                ChainedContent::Inline { bytes: vec![i as u8] },
                1_000 + (i as u64),
            )
            .unwrap();
            let msg = RelayedMessage::new(env);
            prop_assert!(matches!(gate.decide(&msg, 2_000 + (i as u64)), GateDecision::Forward(_)));
            prop_assert!(gate.dedupe_len() <= cap);
            let now_evicted = gate.evicted_count();
            prop_assert!(now_evicted >= prev_evicted);
            prev_evicted = now_evicted;
        }
        prop_assert_eq!(gate.forwarded(), total);
        prop_assert_eq!(gate.evicted_count(), extra as u64);
    }

    #[test]
    fn announcement_relay_sinks_and_publish_report_invariants(
        host in "[a-z][a-z0-9-]{1,12}",
        slashes in 0usize..4,
        outcomes in prop::collection::vec(sink_outcome_strategy(), 0..8),
    ) {
        let url = format!("https://{host}.example/pkarr{}", "/".repeat(slashes));
        let sinks = RelaySinks::new([url.as_str()]).unwrap();
        prop_assert_eq!(sinks.bases().len(), 1);
        prop_assert!(!sinks.bases()[0].ends_with('/'));

        // Unsupported scheme must be rejected cleanly.
        let bad_url = format!("ftp://{host}.example/pkarr");
        prop_assert!(RelaySinks::new([bad_url.as_str()]).is_err());

        let expected_ok = outcomes.iter().any(|o| *o == SinkOutcome::Accepted);
        let expected_contested = outcomes.iter().any(|o| *o == SinkOutcome::Stale);
        let report = PublishReport {
            outcomes: outcomes
                .into_iter()
                .enumerate()
                .map(|(i, o)| (format!("https://r{i}.example"), o))
                .collect(),
        };
        prop_assert_eq!(report.succeeded(), expected_ok);
        prop_assert_eq!(report.contested(), expected_contested);
    }
}

#[test]
fn relay_ingest_initial_metrics_and_default_relay_url_hold() {
    assert_eq!(CHAINED_RELAY_ALPN, b"/id-chained-relay/1");

    let relay_key = SigningKey::from_bytes(&[0x42u8; 32]);
    let gate = RelayGate::new(&relay_key, AllowlistFrontier::new());
    let proto = ChainedRelayProtocol::new(gate, ());
    let metrics = proto.metrics();
    assert_eq!(metrics.total_received(), 0);
    assert_eq!(metrics.total_refused(), 0);
    assert!(!proto.has_boundary_gate());

    let default_sinks = RelaySinks::new([DEVELOPING_TODAY_RELAY]).unwrap();
    assert_eq!(default_sinks.bases(), &[DEVELOPING_TODAY_RELAY.to_owned()]);
}
