//! Property-based integration tests for `id_sync::admission` (Refs #10192).
//!
//! Exercises the public `BridgeBatchAdmission` and `SyncAdmission` contracts:
//! binding/topic allowlist invariants, unauthorized binding/topic/wire rejection,
//! multi-topic and TLS-peer commit/replay idempotency, revocation effective-time
//! gating, durable replay survival across adapter restarts, and lock-free
//! carrier-gate rejection on malformed domains or payloads.

#![forbid(unsafe_code)]

use std::sync::{Arc, Mutex};

use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_core::waiting::WaitingLimits;
use id_events::event_store::{EventStore, Ingest};
use id_store::admission::{LifecycleRejection, OperationId, Reauthorizer};
use id_store::chain::{ChainExt, Event, sign};
use id_sync::admission::{
    BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN, SyncAdmission,
};
use id_sync::bridge::{BridgeStore, VerifiedBridgeBatchReceipt, encode_batch};
use id_sync::federation::slices::b02_key_revocation::{
    RevocationReason, RevocationRecord, RevocationRegistry, RevocationSubject,
};
use p2panda_core::SigningKey;
use proptest::prelude::*;

struct AllowAllReauthorizer;

impl Reauthorizer for AllowAllReauthorizer {
    fn policy_epoch(&self) -> u64 {
        0
    }

    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    out
}

fn make_chain_event(seed: u8) -> Result<Event, String> {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let ext = ChainExt {
        kind: String::from("message"),
        group: None,
        after: Vec::new(),
        tag: None,
        document: None,
        removes: None,
        note: None,
        link: None,
        checkpoint: None,
        rotation: None,
        chat: None,
        anchor: None,
        thread: None,
    };
    sign(&key, 0, None, None, ext).map_err(|err| format!("{err:?}"))
}

fn make_wire_batch(events: &[Event]) -> Vec<u8> {
    encode_batch(
        &events
            .iter()
            .map(|event| event.bytes.clone())
            .collect::<Vec<_>>(),
    )
}

fn allowed_topic_strategy() -> impl Strategy<Value = &'static str> {
    prop_oneof![Just("ws"), Just("http/pull"), Just("http/log")]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    #[test]
    fn prop_bridge_allowlist_and_binding_metadata(
        binding_id in "[a-z0-9_-]{1,24}",
        topic in "[a-z0-9/_-]{0,24}",
    ) {
        prop_assert_eq!(SYNC_DOMAIN, "id/sync");
        prop_assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");

        let admission = BridgeBatchAdmission::memory(
            binding_id.clone(),
            Arc::new(Mutex::new(RevocationRegistry::new())),
        );
        prop_assert_eq!(admission.binding_id(), binding_id.as_str());
        let expected_allowed = matches!(topic.as_str(), "ws" | "http/pull" | "http/log");
        prop_assert_eq!(admission.allows_topic(&topic), expected_allowed);
        let dbg_text = format!("{admission:?}");
        prop_assert!(dbg_text.contains("BridgeBatchAdmission"));
        prop_assert!(dbg_text.contains(&binding_id));
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 16, ..ProptestConfig::default() })]

    #[test]
    fn prop_bridge_rejects_mismatched_binding_disallowed_topic_or_altered_wire(
        author_seed in 1u8..=120u8,
        alt_seed in 121u8..=240u8,
        peer_seed in 1u8..=250u8,
        topic in allowed_topic_strategy(),
        bad_topic in "[a-z]{4,12}",
        now_ms in 1u64..100_000u64,
    ) {
        prop_assume!(!matches!(bad_topic.as_str(), "ws" | "http/pull" | "http/log"));

        let Ok(dir) = tempfile::tempdir() else {
            prop_assert!(false, "tempdir creation must succeed");
            return Ok(());
        };
        let Ok(mut store) = EventStore::open(dir.path(), WaitingLimits::default(), 0) else {
            prop_assert!(false, "EventStore::open must succeed");
            return Ok(());
        };
        let Ok(event) = make_chain_event(author_seed) else {
            prop_assert!(false, "chain event signing must succeed");
            return Ok(());
        };
        let Ok(alt_event) = make_chain_event(alt_seed) else {
            prop_assert!(false, "alt chain event signing must succeed");
            return Ok(());
        };
        let event_id = *event.id.as_bytes();
        let wire = make_wire_batch(&[event]);
        let altered_wire = make_wire_batch(&[alt_event]);

        let peer_key = SigningKey::from_bytes(&[peer_seed; 32]);
        let peer_id = encode_hex(peer_key.verifying_key().as_bytes());
        let binding = "tenant-bridge-check";
        let receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
            binding,
            &peer_id,
            topic,
            &wire,
        );
        let admission = BridgeBatchAdmission::memory(
            binding,
            Arc::new(Mutex::new(RevocationRegistry::new())),
        );

        let wrong_binding = admission.admit(&mut store, &receipt, "other-tenant", topic, &wire, now_ms);
        prop_assert!(matches!(
            wrong_binding,
            Err(LifecycleRejection::Gate(AdmissionRejection::Policy { .. }))
        ));

        let wrong_topic = admission.admit(&mut store, &receipt, binding, &bad_topic, &wire, now_ms);
        prop_assert!(matches!(
            wrong_topic,
            Err(LifecycleRejection::Gate(AdmissionRejection::Policy { .. }))
        ));

        let wrong_wire = admission.admit(&mut store, &receipt, binding, topic, &altered_wire, now_ms);
        prop_assert!(matches!(
            wrong_wire,
            Err(LifecycleRejection::Gate(AdmissionRejection::Policy { .. }))
        ));

        let Ok(stored) = store.bridge_event_bytes(&event_id) else {
            prop_assert!(false, "bridge_event_bytes query must succeed");
            return Ok(());
        };
        prop_assert_eq!(stored, None);
    }

    #[test]
    fn prop_bridge_commits_and_replays_across_topics_and_tls_peer_ids(
        author_a in 1u8..=120u8,
        author_b in 121u8..=240u8,
        peer_tag in "[a-z0-9]{2,12}",
        use_tls_peer in any::<bool>(),
        topic in allowed_topic_strategy(),
        now_ms in 1u64..100_000u64,
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            prop_assert!(false, "tempdir creation must succeed");
            return Ok(());
        };
        let Ok(mut store) = EventStore::open(dir.path(), WaitingLimits::default(), 0) else {
            prop_assert!(false, "EventStore::open must succeed");
            return Ok(());
        };
        let Ok(ev_a) = make_chain_event(author_a) else {
            prop_assert!(false, "event a signing must succeed");
            return Ok(());
        };
        let Ok(ev_b) = make_chain_event(author_b) else {
            prop_assert!(false, "event b signing must succeed");
            return Ok(());
        };
        let wire = make_wire_batch(&[ev_a, ev_b]);

        let peer_id = if use_tls_peer {
            format!("tls-peer-{peer_tag}")
        } else {
            let key = SigningKey::from_bytes(&[author_a.wrapping_add(5); 32]);
            encode_hex(key.verifying_key().as_bytes())
        };
        let binding = "tenant-multi-topic";
        let receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
            binding,
            &peer_id,
            topic,
            &wire,
        );
        let admission = BridgeBatchAdmission::memory(
            binding,
            Arc::new(Mutex::new(RevocationRegistry::new())),
        );

        let Ok(first) = admission.admit(&mut store, &receipt, binding, topic, &wire, now_ms) else {
            prop_assert!(false, "initial Bridge admit must succeed");
            return Ok(());
        };
        prop_assert!(!first.is_already_committed());
        prop_assert_eq!(first.ingest_count(), 2);
        prop_assert!(
            first
                .ingest
                .iter()
                .all(|item| matches!(item, Ingest::Accepted { .. }))
        );

        let Ok(replay) = admission.admit(
            &mut store,
            &receipt,
            binding,
            topic,
            &wire,
            now_ms.saturating_add(1),
        ) else {
            prop_assert!(false, "replay Bridge admit must succeed");
            return Ok(());
        };
        prop_assert!(replay.is_already_committed());
        prop_assert_eq!(replay.ingest_count(), 2);
        prop_assert!(
            replay
                .ingest
                .iter()
                .all(|item| matches!(item, Ingest::Duplicate { .. }))
        );
    }

    #[test]
    fn prop_bridge_tls_peer_revocation_respects_effective_from(
        author_seed in 1u8..=240u8,
        peer_tag in "[a-z0-9]{2,12}",
        effective_from in 2u64..10_000u64,
        before_offset in 1u64..10_000u64,
        after_offset in 0u64..10_000u64,
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            prop_assert!(false, "tempdir creation must succeed");
            return Ok(());
        };
        let Ok(mut store) = EventStore::open(dir.path(), WaitingLimits::default(), 0) else {
            prop_assert!(false, "EventStore::open must succeed");
            return Ok(());
        };
        let Ok(event) = make_chain_event(author_seed) else {
            prop_assert!(false, "chain event signing must succeed");
            return Ok(());
        };
        let event_id = *event.id.as_bytes();
        let wire = make_wire_batch(&[event]);
        let peer_id = format!("tls-revoked-{peer_tag}");

        let mut registry = RevocationRegistry::new();
        let rev_res = registry.apply_revocation(RevocationRecord {
            record_id: String::from("rev-tls-peer"),
            subject: RevocationSubject::Peer(peer_id.clone()),
            effective_from,
            effective_until: None,
            reason: RevocationReason::PeerCompromise,
            recorded_at: 0,
        });
        prop_assert!(rev_res.is_ok());

        let binding = "tenant-tls-rev";
        let receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
            binding,
            &peer_id,
            "http/log",
            &wire,
        );
        let admission = BridgeBatchAdmission::memory(binding, Arc::new(Mutex::new(registry)));

        let revoked_at = effective_from.saturating_add(after_offset);
        let blocked = admission.admit(&mut store, &receipt, binding, "http/log", &wire, revoked_at);
        prop_assert!(matches!(
            blocked,
            Err(LifecycleRejection::Gate(AdmissionRejection::Policy { .. }))
        ));
        let Ok(stored_while_blocked) = store.bridge_event_bytes(&event_id) else {
            prop_assert!(false, "bridge_event_bytes query must succeed");
            return Ok(());
        };
        prop_assert_eq!(stored_while_blocked, None);

        let before_revocation = effective_from.saturating_sub(1 + (before_offset % effective_from));
        let allowed = admission.admit(
            &mut store,
            &receipt,
            binding,
            "http/log",
            &wire,
            before_revocation,
        );
        prop_assert!(allowed.is_ok());
    }

    #[test]
    fn prop_bridge_durable_replay_survives_adapter_recreation(
        author_seed in 1u8..=240u8,
        topic in allowed_topic_strategy(),
        now_ms in 1u64..100_000u64,
    ) {
        let Ok(store_dir) = tempfile::tempdir() else {
            prop_assert!(false, "store tempdir creation must succeed");
            return Ok(());
        };
        let Ok(ledger_dir) = tempfile::tempdir() else {
            prop_assert!(false, "ledger tempdir creation must succeed");
            return Ok(());
        };
        let Ok(mut store) = EventStore::open(store_dir.path(), WaitingLimits::default(), 0) else {
            prop_assert!(false, "EventStore::open must succeed");
            return Ok(());
        };
        let Ok(event) = make_chain_event(author_seed) else {
            prop_assert!(false, "chain event signing must succeed");
            return Ok(());
        };
        let wire = make_wire_batch(&[event]);
        let peer_id = String::from("tls-durable-peer");
        let binding = "tenant-durable";
        let receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
            binding,
            &peer_id,
            topic,
            &wire,
        );

        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let first_adapter = BridgeBatchAdmission::durable(ledger_dir.path(), binding, revocations.clone());
        let Ok(first) = first_adapter.admit(&mut store, &receipt, binding, topic, &wire, now_ms) else {
            prop_assert!(false, "durable first admit must succeed");
            return Ok(());
        };
        prop_assert!(!first.is_already_committed());
        prop_assert_eq!(first.ingest_count(), 1);

        // Recreate a fresh adapter backed by the same durable directory.
        let restarted_adapter = BridgeBatchAdmission::durable(ledger_dir.path(), binding, revocations);
        let Ok(replay) = restarted_adapter.admit(
            &mut store,
            &receipt,
            binding,
            topic,
            &wire,
            now_ms.saturating_add(5),
        ) else {
            prop_assert!(false, "durable replay after restart must succeed");
            return Ok(());
        };
        prop_assert!(replay.is_already_committed());
        prop_assert_eq!(replay.ingest_count(), 1);
        prop_assert!(matches!(replay.ingest.first(), Some(Ingest::Duplicate { .. })));
    }

    #[test]
    fn prop_sync_admission_carrier_gate_rejects_lock_free(
        peer_seed in 1u8..=250u8,
        foreign_domain in "id/[a-z]{3,10}",
        bad_payload in prop::collection::vec(any::<u8>(), 1..32),
        use_foreign_domain in any::<bool>(),
        now_ms in 0u64..100_000u64,
    ) {
        prop_assume!(foreign_domain != SYNC_DOMAIN);

        let Ok(store_dir) = tempfile::tempdir() else {
            prop_assert!(false, "store tempdir creation must succeed");
            return Ok(());
        };
        let Ok(ledger_dir) = tempfile::tempdir() else {
            prop_assert!(false, "ledger tempdir creation must succeed");
            return Ok(());
        };
        let Ok(mut store) = EventStore::open(store_dir.path(), WaitingLimits::default(), 0) else {
            prop_assert!(false, "EventStore::open must succeed");
            return Ok(());
        };

        let peer = SigningKey::from_bytes(&[peer_seed; 32]);
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let gate = AdmissionGate::new(
            GatePolicy::admitting([SYNC_DOMAIN.to_owned()]),
            StaticSignerDirectory::new(),
            ScopeBindingAuthorizer,
        );
        let admission = SyncAdmission::durable(
            ledger_dir.path(),
            gate,
            Arc::new(AllowAllReauthorizer),
            revocations.clone(),
        );

        let domain = if use_foreign_domain {
            foreign_domain
        } else {
            SYNC_DOMAIN.to_owned()
        };
        let Ok(payload_id) = PayloadId::of(HashProfile::RawBlake3_256, &bad_payload) else {
            prop_assert!(false, "PayloadId computation must succeed");
            return Ok(());
        };
        let envelope = Envelope {
            body: Body {
                domain,
                context: String::from("tenant-lockfree"),
                subject: None,
                graph: None,
                predecessor: None,
                signer_id: String::from("peer-a"),
                key: *peer.verifying_key().as_bytes(),
                suite: SUITE_ED25519.to_owned(),
                payload_id,
                payload_length: u64::try_from(bad_payload.len()).unwrap_or(u64::MAX),
            },
            payload: bad_payload,
            signature: [0u8; 64],
        };
        let Ok(context) = AdmissionContext::new(
            encode_hex(peer.verifying_key().as_bytes()),
            "tenant-lockfree",
            "admission:write",
        ) else {
            prop_assert!(false, "AdmissionContext construction must succeed");
            return Ok(());
        };
        let Ok(op_id) = OperationId::new("op-lockfree-carrier-check") else {
            prop_assert!(false, "OperationId construction must succeed");
            return Ok(());
        };

        // Hold the revocation mutex across admit(): malformed domain or non-event payload
        // must fail in the lock-free carrier gate before touching the mutex.
        let Ok(_held_guard) = revocations.lock() else {
            prop_assert!(false, "revocation mutex must lock");
            return Ok(());
        };
        let res = admission.admit(&mut store, op_id, &envelope, &context, now_ms);
        prop_assert!(matches!(
            res,
            Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(_)))
        ));
    }
}
