//! Property-based tests for `id_sync::admission::BridgeBatchAdmission` gate
//! rejection paths (mismatched binding, disallowed topic, tampered wire batch,
//! and malformed canonical batch) plus domain constant invariants (`Refs #10192`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use id_core::admission_gate::AdmissionRejection;
use id_core::waiting::WaitingLimits;
use id_events::event_store::EventStore;
use id_store::admission::LifecycleRejection;
use id_sync::admission::{BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN};
use id_sync::bridge::VerifiedBridgeBatchReceipt;
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use proptest::prelude::*;

const ALLOWED_TOPICS: [&str; 3] = ["ws", "http/pull", "http/log"];

fn arb_allowed_topic() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("ws"),
        Just("http/pull"),
        Just("http/log"),
    ]
}

fn hex_peer_id(seed: [u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for byte in seed {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

#[test]
fn admission_domain_constants_are_distinct_and_canonical() {
    assert_eq!(SYNC_DOMAIN, "id/sync");
    assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");
    assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 32, ..ProptestConfig::default() })]

    #[test]
    fn bridge_admit_rejects_mismatched_binding_id_at_policy_gate(
        adapter_binding in "[a-z0-9_-]{1,24}",
        request_binding in "[a-z0-9_-]{1,24}",
        topic in arb_allowed_topic(),
        peer_seed in any::<[u8; 32]>(),
        wire in prop::collection::vec(any::<u8>(), 0..32),
        now_ms in any::<u64>(),
    ) {
        prop_assume!(adapter_binding != request_binding);

        let dir = tempfile::tempdir().expect("tempdir must succeed");
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
            .expect("EventStore::open must succeed");
        let admission = BridgeBatchAdmission::memory(
            adapter_binding.clone(),
            Arc::new(Mutex::new(RevocationRegistry::new())),
        );
        prop_assert_eq!(admission.binding_id(), adapter_binding.as_str());

        let peer_id = hex_peer_id(peer_seed);
        let receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
            &request_binding,
            &peer_id,
            topic,
            &wire,
        );

        let err = admission
            .admit(&mut store, &receipt, &request_binding, topic, &wire, now_ms)
            .expect_err("mismatched binding_id must be rejected at policy gate");
        prop_assert!(matches!(
            err,
            LifecycleRejection::Gate(AdmissionRejection::Policy { .. })
        ));
    }

    #[test]
    fn bridge_admit_rejects_disallowed_topics_at_policy_gate(
        binding in "[a-z0-9_-]{1,24}",
        bad_topic in ".*",
        peer_seed in any::<[u8; 32]>(),
        wire in prop::collection::vec(any::<u8>(), 0..32),
        now_ms in any::<u64>(),
    ) {
        prop_assume!(!ALLOWED_TOPICS.contains(&bad_topic.as_str()));

        let dir = tempfile::tempdir().expect("tempdir must succeed");
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
            .expect("EventStore::open must succeed");
        let admission = BridgeBatchAdmission::memory(
            binding.clone(),
            Arc::new(Mutex::new(RevocationRegistry::new())),
        );
        prop_assert!(!admission.allows_topic(&bad_topic));

        let peer_id = hex_peer_id(peer_seed);
        let receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
            &binding,
            &peer_id,
            &bad_topic,
            &wire,
        );

        let err = admission
            .admit(&mut store, &receipt, &binding, &bad_topic, &wire, now_ms)
            .expect_err("disallowed topic must be rejected at policy gate");
        prop_assert!(matches!(
            err,
            LifecycleRejection::Gate(AdmissionRejection::Policy { .. })
        ));
    }

    #[test]
    fn bridge_admit_rejects_tampered_wire_batch_against_receipt_at_policy_gate(
        binding in "[a-z0-9_-]{1,24}",
        topic in arb_allowed_topic(),
        peer_seed in any::<[u8; 32]>(),
        orig_wire in prop::collection::vec(any::<u8>(), 1..32),
        flip_idx in any::<usize>(),
        now_ms in any::<u64>(),
    ) {
        let mut tampered_wire = orig_wire.clone();
        let idx = flip_idx % tampered_wire.len();
        tampered_wire[idx] ^= 0x01;

        let dir = tempfile::tempdir().expect("tempdir must succeed");
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
            .expect("EventStore::open must succeed");
        let admission = BridgeBatchAdmission::memory(
            binding.clone(),
            Arc::new(Mutex::new(RevocationRegistry::new())),
        );

        let peer_id = hex_peer_id(peer_seed);
        let receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
            &binding,
            &peer_id,
            topic,
            &orig_wire,
        );

        let err = admission
            .admit(&mut store, &receipt, &binding, topic, &tampered_wire, now_ms)
            .expect_err("tampered wire batch must fail receipt verification at policy gate");
        prop_assert!(matches!(
            err,
            LifecycleRejection::Gate(AdmissionRejection::Policy { .. })
        ));
    }

    #[test]
    fn bridge_admit_rejects_non_canonical_wire_batch_as_malformed_after_policy_pass(
        binding in "[a-z0-9_-]{1,24}",
        topic in arb_allowed_topic(),
        peer_seed in any::<[u8; 32]>(),
        tail in prop::collection::vec(any::<u8>(), 0..32),
        now_ms in any::<u64>(),
    ) {
        // Prefix with an impossible/oversized frame header so decode_batch always rejects.
        let mut bad_wire = vec![0xFF, 0xFF, 0xFF, 0xFF, 0x00, 0xFE];
        bad_wire.extend_from_slice(&tail);

        let dir = tempfile::tempdir().expect("tempdir must succeed");
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
            .expect("EventStore::open must succeed");
        let admission = BridgeBatchAdmission::memory(
            binding.clone(),
            Arc::new(Mutex::new(RevocationRegistry::new())),
        );

        let peer_id = hex_peer_id(peer_seed);
        let receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
            &binding,
            &peer_id,
            topic,
            &bad_wire,
        );

        let err = admission
            .admit(&mut store, &receipt, &binding, topic, &bad_wire, now_ms)
            .expect_err("non-canonical Bridge batch must be rejected as Malformed");
        prop_assert!(matches!(
            err,
            LifecycleRejection::Gate(AdmissionRejection::Malformed(_))
        ));
    }
}
