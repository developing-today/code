//! Property-based tests auditing `id_sync::admission` (`SyncAdmission` and
//! `BridgeBatchAdmission`):
//!
//! 1. Non-hex TLS peer identity handling and half-open `[effective_from,
//!    effective_until)` revocation windows on `BridgeBatchAdmission::admit`.
//! 2. Cross-topic operation-idempotency vs. content-idempotency (`AlreadyCommitted`
//!    on same-topic replay vs. `Committed` with `Ingest::Duplicate` on a distinct
//!    allowed topic).
//! 3. `BridgeBatchAdmission::durable` ledger persistence across adapter restarts.
//! 4. Poisoned `RevocationRegistry` mutex fail-closed recovery without panicking.
//! 5. Lock-free `SyncAdmission` carrier decode rejecting foreign domains and
//!    malformed chain-event payloads while the revocation mutex is held.
//! 6. Gate-level rejection of mismatched `binding_id` or disallowed topics before
//!    any store mutation.
//!
//! Producer telemetry:
//! - Model: `Gemini` (runtime exposes generic name `Gemini`)
//! - Timestamp (UTC): `2027-01-02T00:49:58Z`
//! - Timestamp (America/Chicago): `2027-01-01T18:49:58-06:00`
//! - Seed: `97f8568eae80a9c1` (Rank `#1` of `1` eligible `pub` module,
//!   `pkgs/id/crates/id-sync/src/admission.rs`)
//! - Refs: `#10192`, `#17198`, `#17179`

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_core::waiting::WaitingLimits;
use id_events::event_store::{EventStore, Ingest};
use id_store::admission::{
    AdmissionPipeline, LifecycleRejection, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    PipelineOutcome, Reauthorizer,
};
use id_store::chain::{ChainExt, Event, sign};
use id_sync::admission::{BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN, SyncAdmission};
use id_sync::bridge::{BridgeStore, VerifiedBridgeBatchReceipt, encode_batch};
use id_sync::federation::slices::b02_key_revocation::{
    RevocationReason, RevocationRecord, RevocationRegistry, RevocationSubject,
};
use p2panda_core::SigningKey;
use proptest::prelude::*;

const ALLOWED_TOPICS: [&str; 3] = ["ws", "http/pull", "http/log"];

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

fn hex_encode_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(char::from(HEX[usize::from(b >> 4)]));
        out.push(char::from(HEX[usize::from(b & 0x0f)]));
    }
    out
}

fn signed_chain_event(author_seed: u8, seq_num: u64) -> Event {
    let key = SigningKey::from_bytes(&[author_seed; 32]);
    let ext = ChainExt {
        kind: "message".to_owned(),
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
    sign(&key, seq_num, None, None, ext).unwrap()
}

fn encode_events(events: &[Event]) -> Vec<u8> {
    let raw: Vec<Vec<u8>> = events.iter().map(|ev| ev.bytes.clone()).collect();
    encode_batch(&raw)
}

fn make_sync_admission(revocations: Arc<Mutex<RevocationRegistry>>) -> SyncAdmission {
    let gate = AdmissionGate::new(
        GatePolicy::admitting([SYNC_DOMAIN.to_owned()]),
        StaticSignerDirectory::new(),
        ScopeBindingAuthorizer,
    );
    let pipeline = AdmissionPipeline::new(
        gate,
        Arc::new(AllowAllReauthorizer),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    SyncAdmission::new(pipeline, revocations)
}

fn make_envelope(domain: &str, tenant: &str, key: [u8; 32], payload: &[u8]) -> Envelope {
    let payload_length = u64::try_from(payload.len()).unwrap();
    let body = Body {
        domain: domain.to_owned(),
        context: tenant.to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "peer-a".to_owned(),
        key,
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(HashProfile::RawBlake3_256, payload).unwrap(),
        payload_length,
    };
    Envelope {
        body,
        payload: payload.to_vec(),
        signature: [0_u8; 64],
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 32, ..ProptestConfig::default() })]

    #[test]
    fn tls_peer_half_open_revocation_window_enforced_at_gate(
        peer_suffix in "[a-z0-9]{1,12}",
        author_seed in 1_u8..=240_u8,
        effective_from in 10_u64..1_000_u64,
        window_len in 1_u64..1_000_u64,
        topic_idx in 0_usize..3_usize,
    ) {
        let topic = ALLOWED_TOPICS[topic_idx];
        let binding = "tenant-tls-window";
        let tls_peer_id = format!("tls-peer-{peer_suffix}");
        let effective_until = effective_from + window_len;

        let mut registry = RevocationRegistry::new();
        registry
            .apply_revocation(RevocationRecord {
                record_id: "tls-window-rev".to_owned(),
                subject: RevocationSubject::Peer(tls_peer_id.clone()),
                effective_from,
                effective_until: Some(effective_until),
                reason: RevocationReason::PeerCompromise,
                recorded_at: 0,
            })
            .unwrap();

        let admission = BridgeBatchAdmission::memory(binding, Arc::new(Mutex::new(registry)));
        let event_inside = signed_chain_event(author_seed, 0);
        let event_inside_id = *event_inside.id.as_bytes();
        let wire_inside = encode_events(std::slice::from_ref(&event_inside));
        let receipt_inside = VerifiedBridgeBatchReceipt::after_authenticated_transport(
            binding,
            &tls_peer_id,
            topic,
            &wire_inside,
        );

        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();

        // Inside [effective_from, effective_until): must refuse at gate without mutating store.
        let denied_start = admission
            .admit(&mut store, &receipt_inside, binding, topic, &wire_inside, effective_from)
            .unwrap_err();
        prop_assert_eq!(denied_start.stage(), "gate");
        prop_assert_eq!(denied_start.class(), "policy");
        prop_assert_eq!(store.bridge_event_bytes(&event_inside_id).unwrap(), None);

        let denied_last = admission
            .admit(&mut store, &receipt_inside, binding, topic, &wire_inside, effective_until - 1)
            .unwrap_err();
        prop_assert_eq!(denied_last.stage(), "gate");
        prop_assert_eq!(denied_last.class(), "policy");
        prop_assert_eq!(store.bridge_event_bytes(&event_inside_id).unwrap(), None);

        // Strictly before effective_from: allowed and commits.
        let admitted_before = admission
            .admit(&mut store, &receipt_inside, binding, topic, &wire_inside, effective_from - 1)
            .unwrap();
        prop_assert!(!admitted_before.is_already_committed());
        prop_assert_eq!(admitted_before.ingest_count(), 1);
        prop_assert!(matches!(admitted_before.ingest[0], Ingest::Accepted { .. }));

        // At effective_until (half-open upper bound): allowed again for a fresh batch.
        let event_after = signed_chain_event(author_seed.wrapping_add(1).max(1), 0);
        let wire_after = encode_events(std::slice::from_ref(&event_after));
        let receipt_after = VerifiedBridgeBatchReceipt::after_authenticated_transport(
            binding,
            &tls_peer_id,
            topic,
            &wire_after,
        );
        let admitted_after = admission
            .admit(&mut store, &receipt_after, binding, topic, &wire_after, effective_until)
            .unwrap();
        prop_assert!(!admitted_after.is_already_committed());
        prop_assert_eq!(admitted_after.ingest_count(), 1);
    }

    #[test]
    fn cross_topic_batch_uses_distinct_operation_id_while_same_topic_replays_from_ledger(
        author_seed in 1_u8..=240_u8,
        peer_seed in 1_u8..=240_u8,
        topic_a_idx in 0_usize..3_usize,
        topic_step in 1_usize..=2_usize,
        now_ms in 1_u64..100_000_u64,
    ) {
        let topic_a = ALLOWED_TOPICS[topic_a_idx];
        let topic_b = ALLOWED_TOPICS[(topic_a_idx + topic_step) % ALLOWED_TOPICS.len()];
        let binding = "tenant-cross-topic";

        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let admission = BridgeBatchAdmission::memory(
            binding,
            Arc::new(Mutex::new(RevocationRegistry::new())),
        );

        let event = signed_chain_event(author_seed, 0);
        let wire = encode_events(std::slice::from_ref(&event));
        let peer_key = SigningKey::from_bytes(&[peer_seed; 32]);
        let peer_id = hex_encode_lower(peer_key.verifying_key().as_bytes());

        let receipt_a = VerifiedBridgeBatchReceipt::after_authenticated_transport(
            binding,
            &peer_id,
            topic_a,
            &wire,
        );
        let first = admission
            .admit(&mut store, &receipt_a, binding, topic_a, &wire, now_ms)
            .unwrap();
        prop_assert!(!first.is_already_committed());
        prop_assert_eq!(first.ingest_count(), 1);
        prop_assert!(matches!(first.ingest[0], Ingest::Accepted { .. }));

        // Exact replay on topic_a resolves from the operation ledger without re-ingesting.
        let same_topic_replay = admission
            .admit(&mut store, &receipt_a, binding, topic_a, &wire, now_ms + 1)
            .unwrap();
        prop_assert!(same_topic_replay.is_already_committed());
        prop_assert_eq!(same_topic_replay.ingest_count(), 1);
        prop_assert!(matches!(same_topic_replay.ingest[0], Ingest::Duplicate { .. }));

        // Same wire batch on topic_b derives a distinct operation ID, so it commits as a
        // new pipeline run whose store ingest decides Duplicate (content-idempotency).
        let receipt_b = VerifiedBridgeBatchReceipt::after_authenticated_transport(
            binding,
            &peer_id,
            topic_b,
            &wire,
        );
        let other_topic = admission
            .admit(&mut store, &receipt_b, binding, topic_b, &wire, now_ms + 2)
            .unwrap();
        prop_assert!(!other_topic.is_already_committed());
        prop_assert!(matches!(other_topic.pipeline, PipelineOutcome::Committed { .. }));
        prop_assert_eq!(other_topic.ingest_count(), 1);
        prop_assert!(matches!(other_topic.ingest[0], Ingest::Duplicate { .. }));
    }

    #[test]
    fn durable_bridge_admission_replays_as_already_committed_across_restart(
        author_a in 1_u8..=120_u8,
        author_b in 121_u8..=240_u8,
        peer_seed in 1_u8..=240_u8,
        topic_idx in 0_usize..3_usize,
        now_ms in 1_u64..100_000_u64,
    ) {
        let topic = ALLOWED_TOPICS[topic_idx];
        let binding = "tenant-durable-restart";
        let store_dir = tempfile::tempdir().unwrap();
        let ledger_dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(store_dir.path(), WaitingLimits::default(), 0).unwrap();

        let events = vec![signed_chain_event(author_a, 0), signed_chain_event(author_b, 0)];
        let wire = encode_events(&events);
        let peer_key = SigningKey::from_bytes(&[peer_seed; 32]);
        let peer_id = hex_encode_lower(peer_key.verifying_key().as_bytes());
        let receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
            binding,
            &peer_id,
            topic,
            &wire,
        );

        {
            let first_instance = BridgeBatchAdmission::durable(
                ledger_dir.path(),
                binding,
                Arc::new(Mutex::new(RevocationRegistry::new())),
            );
            let outcome = first_instance
                .admit(&mut store, &receipt, binding, topic, &wire, now_ms)
                .unwrap();
            prop_assert!(!outcome.is_already_committed());
            prop_assert_eq!(outcome.ingest_count(), 2);
            prop_assert!(
                outcome
                    .ingest
                    .iter()
                    .all(|item| matches!(item, Ingest::Accepted { .. }))
            );
        }

        // Reconstruct durable adapter from the same directory: exact replay must resolve
        // as AlreadyCommitted with Duplicate readback outcomes.
        let restarted = BridgeBatchAdmission::durable(
            ledger_dir.path(),
            binding,
            Arc::new(Mutex::new(RevocationRegistry::new())),
        );
        let replay = restarted
            .admit(&mut store, &receipt, binding, topic, &wire, now_ms + 5)
            .unwrap();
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
    fn poisoned_revocation_mutex_recovers_and_enforces_author_revocation(
        author_seed in 1_u8..=240_u8,
        peer_seed in 1_u8..=240_u8,
        now_ms in 0_u64..10_000_u64,
    ) {
        let binding = "tenant-poisoned-mutex";
        let author_key = SigningKey::from_bytes(&[author_seed; 32]);
        let mut registry = RevocationRegistry::new();
        registry
            .apply_revocation(RevocationRecord {
                record_id: "rev-poisoned".to_owned(),
                subject: RevocationSubject::Key(*author_key.verifying_key().as_bytes()),
                effective_from: 0,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: 0,
            })
            .unwrap();

        let shared = Arc::new(Mutex::new(registry));
        let poison_clone = Arc::clone(&shared);
        let _ = std::thread::spawn(move || {
            let _guard = poison_clone.lock().unwrap();
            panic!("intentional poison for fail-closed recovery test");
        })
        .join();
        prop_assert!(shared.is_poisoned());

        let admission = BridgeBatchAdmission::memory(binding, shared);
        let event = signed_chain_event(author_seed, 0);
        let event_id = *event.id.as_bytes();
        let wire = encode_events(std::slice::from_ref(&event));
        let peer_key = SigningKey::from_bytes(&[peer_seed; 32]);
        let peer_id = hex_encode_lower(peer_key.verifying_key().as_bytes());
        let receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
            binding,
            &peer_id,
            "http/pull",
            &wire,
        );

        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let rejected = admission
            .admit(&mut store, &receipt, binding, "http/pull", &wire, now_ms)
            .unwrap_err();
        prop_assert_eq!(rejected.stage(), "gate");
        prop_assert_eq!(rejected.class(), "policy");
        prop_assert_eq!(store.bridge_event_bytes(&event_id).unwrap(), None);
    }

    #[test]
    fn sync_admission_rejects_malformed_or_foreign_carrier_without_locking_revocations(
        peer_seed in 1_u8..=240_u8,
        bad_payload in prop::collection::vec(any::<u8>(), 0..64),
        foreign_domain in "[a-z0-9/_-]{1,24}".prop_filter(
            "must not equal SYNC_DOMAIN",
            |d| d != SYNC_DOMAIN,
        ),
        use_foreign_domain in any::<bool>(),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let peer = SigningKey::from_bytes(&[peer_seed; 32]);
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let admission = make_sync_admission(Arc::clone(&revocations));
        let tenant = "tenant-lock-free";
        let ctx = AdmissionContext::new("peer-a", tenant, "admission:write").unwrap();

        let (domain, payload) = if use_foreign_domain {
            let valid_event = signed_chain_event(peer_seed, 0);
            (foreign_domain.as_str(), valid_event.bytes)
        } else {
            (SYNC_DOMAIN, bad_payload)
        };
        let envelope = make_envelope(
            domain,
            tenant,
            *peer.verifying_key().as_bytes(),
            &payload,
        );

        // Hold the revocation mutex across SyncAdmission::admit: carrier decode must
        // fail before touching the mutex (otherwise this single-threaded call deadlocks).
        let _held_guard = revocations.lock().unwrap();
        let result = admission.admit(
            &mut store,
            OperationId::new("op-lock-free-audit").unwrap(),
            &envelope,
            &ctx,
            100,
        );
        prop_assert!(matches!(
            result,
            Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(_)))
        ));
    }

    #[test]
    fn unauthorized_binding_or_disallowed_topic_refuses_before_store_mutation(
        configured_binding in "[a-z0-9_-]{2,16}",
        wrong_suffix in "[a-z0-9]{1,8}",
        bad_topic in "[a-z0-9/_-]{1,20}".prop_filter(
            "must not be an allowed Bridge topic",
            |t| !ALLOWED_TOPICS.contains(&t.as_str()),
        ),
        author_seed in 1_u8..=240_u8,
        mismatch_binding in any::<bool>(),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let admission = BridgeBatchAdmission::memory(
            &configured_binding,
            Arc::new(Mutex::new(RevocationRegistry::new())),
        );

        let event = signed_chain_event(author_seed, 0);
        let event_id = *event.id.as_bytes();
        let wire = encode_events(std::slice::from_ref(&event));
        let peer_id = "tls-peer-unauth";

        let (call_binding, call_topic) = if mismatch_binding {
            (format!("{configured_binding}-{wrong_suffix}"), "ws".to_owned())
        } else {
            (configured_binding, bad_topic)
        };
        let receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
            &call_binding,
            peer_id,
            &call_topic,
            &wire,
        );

        let err = admission
            .admit(&mut store, &receipt, &call_binding, &call_topic, &wire, 50)
            .unwrap_err();
        prop_assert_eq!(err.stage(), "gate");
        prop_assert_eq!(err.class(), "policy");
        prop_assert_eq!(store.bridge_event_bytes(&event_id).unwrap(), None);
    }
}

#[test]
fn admission_domain_constants_match_contract() {
    assert_eq!(SYNC_DOMAIN, "id/sync");
    assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");
}
