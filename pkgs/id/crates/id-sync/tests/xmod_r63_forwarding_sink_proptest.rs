//! Run 63 property-based audit tests for `id_sync::forwarding_sink`.
//!
//! Covers:
//! - `ForwardingMetrics` emptiness and saturating `delta_since` monotonicity/underflow bounds.
//! - `Vec<(String, EndpointAddr)>` `NextPeers` order/duplicate preservation and `DropLocal` no-op.
//! - `ForwardingSink` builder accessors, `Debug` formatting, and synchronous `ChainedSink::deliver`
//!   invariants across self/arrival exclusion, dynamic `MembershipFrontier` filtering, and
//!   single-evaluation `RelayBoundaryGate` refusal without network fan-out.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::Result;
use ed25519_dalek::SigningKey;
use id_core::boundary_surfaces::FrameworkOutcome;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, HopRecord, RelayedMessage};
use id_sync::forwarding_sink::{
    DropLocal, ForwardingMetrics, ForwardingSink, LocalSink, NextPeers,
};
use id_sync::relay_gate::MembershipFrontier;
use id_sync::relay_ingest::{ChainedSink, RelayBoundaryGate};
use iroh::EndpointAddr;
use iroh::endpoint::{Endpoint, RelayMode, presets};
use iroh_base::SecretKey;
use proptest::prelude::*;
use proptest::test_runner::{Config, TestCaseError, TestRunner};

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(char::from(HEX[usize::from(b >> 4)]));
        out.push(char::from(HEX[usize::from(b & 0x0f)]));
    }
    out
}

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn key_id(seed: u8) -> String {
    hex_encode(&signing_key(seed).verifying_key().to_bytes())
}

fn dummy_addr(seed: u8) -> EndpointAddr {
    EndpointAddr::from(SecretKey::from_bytes(&[seed; 32]).public())
}

fn signed_direct_message(origin_seed: u8, group: &str, payload: Vec<u8>) -> Result<RelayedMessage> {
    let envelope = ChainedEnvelope::signed(
        &signing_key(origin_seed),
        group,
        0,
        Vec::new(),
        "durable",
        ChainedContent::Inline { bytes: payload },
        1_000,
    )?;
    Ok(RelayedMessage::new(envelope))
}

struct RecordingLocal {
    received: Arc<Mutex<Vec<String>>>,
}

impl LocalSink for RecordingLocal {
    fn deliver(&self, forwarded: &RelayedMessage) {
        if let Ok(mut guard) = self.received.lock() {
            guard.push(forwarded.envelope.origin.clone());
        }
    }
}

struct StaticFrontier {
    group: String,
    allowed: BTreeSet<String>,
}

impl MembershipFrontier for StaticFrontier {
    fn is_authorized(&self, origin: &str, group: &str) -> bool {
        group == self.group && self.allowed.contains(origin)
    }
}

struct CountingDenyBoundary {
    checks: Arc<AtomicUsize>,
}

impl RelayBoundaryGate for CountingDenyBoundary {
    fn check_relay(&self, _subject: &str) -> FrameworkOutcome {
        self.checks.fetch_add(1, Ordering::SeqCst);
        FrameworkOutcome::Deny {
            placement: Vec::new(),
            assurance: Vec::new(),
        }
    }
}

fn metrics_strategy() -> impl Strategy<Value = ForwardingMetrics> {
    (
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
    )
        .prop_map(
            |(
                local_delivered,
                boundary_refused,
                fanout_spawned,
                fanout_delivered,
                fanout_failed,
            )| {
                ForwardingMetrics {
                    local_delivered,
                    boundary_refused,
                    fanout_spawned,
                    fanout_delivered,
                    fanout_failed,
                }
            },
        )
}

proptest! {
    #[test]
    fn forwarding_metrics_is_empty_and_delta_since_saturates(
        a in metrics_strategy(),
        b in metrics_strategy(),
    ) {
        let zero = ForwardingMetrics::default();
        prop_assert!(zero.is_empty());
        prop_assert_eq!(a.delta_since(&zero), a);
        prop_assert!(a.delta_since(&a).is_empty());

        let expected_empty = a.local_delivered == 0
            && a.boundary_refused == 0
            && a.fanout_spawned == 0
            && a.fanout_delivered == 0
            && a.fanout_failed == 0;
        prop_assert_eq!(a.is_empty(), expected_empty);

        let delta = a.delta_since(&b);
        prop_assert_eq!(delta.local_delivered, a.local_delivered.saturating_sub(b.local_delivered));
        prop_assert_eq!(delta.boundary_refused, a.boundary_refused.saturating_sub(b.boundary_refused));
        prop_assert_eq!(delta.fanout_spawned, a.fanout_spawned.saturating_sub(b.fanout_spawned));
        prop_assert_eq!(delta.fanout_delivered, a.fanout_delivered.saturating_sub(b.fanout_delivered));
        prop_assert_eq!(delta.fanout_failed, a.fanout_failed.saturating_sub(b.fanout_failed));
    }

    #[test]
    fn vec_next_peers_and_drop_local_preserve_contract(
        peer_seeds in proptest::collection::vec(1u8..=20, 0..=16),
        origin_seed in 1u8..=20,
        payload in proptest::collection::vec(any::<u8>(), 0..=32),
    ) {
        let peers: Vec<(String, EndpointAddr)> = peer_seeds
            .iter()
            .map(|&s| (key_id(s), dummy_addr(s)))
            .collect();
        let returned = peers.next_peers();
        prop_assert_eq!(returned.len(), peers.len());
        let expected_ids: Vec<&str> = peers.iter().map(|(id, _)| id.as_str()).collect();
        let actual_ids: Vec<&str> = returned.iter().map(|(id, _)| id.as_str()).collect();
        prop_assert_eq!(actual_ids, expected_ids);

        let msg = signed_direct_message(origin_seed, "group-prop", payload)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let drop_local = DropLocal;
        drop_local.deliver(&msg);
        let drop_local_debug = format!("{:?}", drop_local);
        prop_assert!(drop_local_debug.contains("DropLocal"));
    }
}

#[tokio::test]
async fn forwarding_sink_deliver_enforces_filtering_and_single_boundary_check() -> Result<()> {
    let ep = Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await?;

    let mut runner = TestRunner::new(Config::with_cases(48));
    let strategy = (
        1u8..=10,
        1u8..=10,
        1u8..=10,
        any::<bool>(),
        proptest::collection::vec(1u8..=10, 0..=12),
        proptest::collection::btree_set(1u8..=10, 0..=10),
    );

    let outcome = runner.run(
        &strategy,
        |(self_seed, origin_seed, prev_hop_seed, has_prev_hop, peer_seeds, allowed_seeds)| {
            let self_id = key_id(self_seed);
            let origin_id = key_id(origin_seed);
            let prev_hop_id = key_id(prev_hop_seed);
            let arrival_id = if has_prev_hop {
                prev_hop_id.clone()
            } else {
                origin_id.clone()
            };

            let peers: Vec<(String, EndpointAddr)> = peer_seeds
                .iter()
                .map(|&s| (key_id(s), dummy_addr(s)))
                .collect();
            let allowed_ids: BTreeSet<String> = allowed_seeds.iter().map(|&s| key_id(s)).collect();

            let received = Arc::new(Mutex::new(Vec::new()));
            let checks = Arc::new(AtomicUsize::new(0));
            let frontier = Arc::new(StaticFrontier {
                group: "group-sync".to_owned(),
                allowed: allowed_ids.clone(),
            });
            let gate = Arc::new(CountingDenyBoundary {
                checks: Arc::clone(&checks),
            });

            let base_sink = ForwardingSink::fanning_out(self_id.clone(), ep.clone(), Vec::new());
            prop_assert!(!base_sink.has_boundary_gate());
            prop_assert!(!base_sink.has_group_frontier());
            prop_assert_eq!(base_sink.self_id(), self_id.as_str());
            prop_assert!(base_sink.metrics().is_empty());

            let sink = ForwardingSink::new(
                self_id.clone(),
                ep.clone(),
                peers.clone(),
                RecordingLocal {
                    received: Arc::clone(&received),
                },
            )
            .with_group_frontier(frontier)
            .with_boundary_gate(gate);

            prop_assert!(sink.has_boundary_gate());
            prop_assert!(sink.has_group_frontier());
            let dbg = format!("{sink:?}");
            prop_assert!(dbg.contains("ForwardingSink"));
            prop_assert!(dbg.contains(&self_id));

            let mut msg = signed_direct_message(origin_seed, "group-sync", b"audit".to_vec())
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            if has_prev_hop {
                msg.hops.push(HopRecord {
                    relay: self_id.clone(),
                    previous_hop: Some(prev_hop_id),
                    received_at: 1_001,
                    signature: String::new(),
                });
            }

            let before = sink.metrics();
            sink.deliver(&msg);
            let after = sink.metrics();
            let delta = after.delta_since(&before);

            prop_assert_eq!(delta.local_delivered, 1);
            prop_assert_eq!(delta.fanout_spawned, 0);
            prop_assert_eq!(delta.fanout_delivered, 0);
            prop_assert_eq!(delta.fanout_failed, 0);
            if let Ok(guard) = received.lock() {
                prop_assert_eq!(guard.as_slice(), &[origin_id]);
            } else {
                return Err(TestCaseError::fail("local sink mutex poisoned"));
            }

            let expected_eligible_targets = peers
                .iter()
                .filter(|(id, _)| id != &self_id && id != &arrival_id && allowed_ids.contains(id))
                .count();
            if expected_eligible_targets == 0 {
                prop_assert_eq!(checks.load(Ordering::SeqCst), 0);
                prop_assert_eq!(delta.boundary_refused, 0);
            } else {
                prop_assert_eq!(checks.load(Ordering::SeqCst), 1);
                prop_assert_eq!(delta.boundary_refused, 1);
            }

            Ok(())
        },
    );

    if let Err(err) = outcome {
        anyhow::bail!("ForwardingSink property suite failed: {err}");
    }
    ep.close().await;
    Ok(())
}
