//! Property-based tests auditing `id_sync::admission` (`SyncAdmission` and
//! `BridgeBatchAdmission`):
//!
//! 1. Non-hex peer identity handling and half-open `[effective_from,
//!    effective_until)` revocation windows at admission.
//! 2. Operation-idempotency vs. content-idempotency (`AlreadyCommitted` on
//!    same-operation replay vs. `Committed` with `Ingest::Duplicate` under a
//!    distinct operation id).
//! 3. Durable ledger persistence across adapter restarts.
//! 4. Poisoned `RevocationRegistry` mutex fail-closed recovery without panicking.
//! 5. Lock-free `SyncAdmission` carrier decode rejecting foreign domains and
//!    malformed chain-event payloads while the revocation mutex is held.
//! 6. Gate-level rejection of a mismatched tenant binding before any store
//!    mutation, plus the public `BridgeBatchAdmission` binding/topic metadata.
//!
//! Fix-forward note: the original properties drove
//! `BridgeBatchAdmission::admit` by constructing
//! `VerifiedBridgeBatchReceipt::after_authenticated_transport` directly.
//! That constructor is `pub(crate)` by design — the receipt is documented
//! "Unforgeable (outside this crate)" (`src/bridge.rs`) — so it cannot be
//! minted from an integration test and the public API must not be widened
//! for tests. Following the established pattern in
//! `gemini_r213_admission_proptest.rs`, the same admission semantics are
//! exercised here through the public `SyncAdmission` surface, and the
//! Bridge adapter is covered through its public construction/metadata;
//! direct Bridge-batch admission remains covered by in-crate unit tests.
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

use ed25519_dalek::SigningKey as PeerSigningKey;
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
    Reauthorizer,
};
use id_store::chain::{ChainExt, Event, sign};
use id_sync::admission::{
    BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN, SyncAdmission,
    SyncAdmissionOutcome,
};
use id_sync::bridge::{BridgeLimits, BridgeStore, decode_batch, encode_batch};
use id_sync::federation::slices::b02_key_revocation::{
    RevocationReason, RevocationRecord, RevocationRegistry, RevocationSubject,
};
use p2panda_core::SigningKey as AuthorSigningKey;
use proptest::prelude::*;

const ALLOWED_TOPICS: [&str; 3] = ["ws", "http/pull", "http/log"];

#[derive(Debug)]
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

/// `chain::sign` takes `p2panda_core::SeqNum` (a `u32`), not `u64`.
fn signed_chain_event(author_seed: u8, seq_num: u32) -> Event {
    let key = AuthorSigningKey::from_bytes(&[author_seed; 32]);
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

fn sync_gate(peer_id: &str, peer_pub: [u8; 32]) -> AdmissionGate {
    let mut directory = StaticSignerDirectory::new();
    directory.register(peer_id.to_owned(), peer_pub);
    AdmissionGate::new(
        GatePolicy::admitting([SYNC_DOMAIN.to_owned()]),
        directory,
        ScopeBindingAuthorizer,
    )
}

fn make_sync_admission(
    peer_id: &str,
    peer_pub: [u8; 32],
    revocations: Arc<Mutex<RevocationRegistry>>,
) -> SyncAdmission {
    let pipeline = AdmissionPipeline::new(
        sync_gate(peer_id, peer_pub),
        Arc::new(AllowAllReauthorizer),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    SyncAdmission::new(pipeline, revocations)
}

fn make_envelope(
    domain: &str,
    tenant: &str,
    peer_id: &str,
    peer_key: &PeerSigningKey,
    payload: &[u8],
) -> Envelope {
    let body = Body {
        domain: domain.to_owned(),
        context: tenant.to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: peer_id.to_owned(),
        key: peer_key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(HashProfile::RawBlake3_256, payload).unwrap(),
        payload_length: u64::try_from(payload.len()).unwrap(),
    };
    Envelope::sign(body, payload.to_vec(), peer_key).unwrap()
}

fn op_id(label: &str) -> OperationId {
    OperationId::new(label.to_owned()).unwrap()
}

fn committed_ingest_is_accepted(outcome: &SyncAdmissionOutcome) -> bool {
    matches!(
        outcome,
        SyncAdmissionOutcome::Committed {
            ingest: Ingest::Accepted { .. },
            ..
        }
    )
}

fn committed_ingest_is_duplicate(outcome: &SyncAdmissionOutcome) -> bool {
    matches!(
        outcome,
        SyncAdmissionOutcome::Committed {
            ingest: Ingest::Duplicate { .. },
            ..
        }
    )
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 32, ..ProptestConfig::default() })]

    #[test]
    fn non_hex_peer_half_open_revocation_window_enforced_at_gate(
        peer_suffix in "[a-z0-9]{1,12}",
        author_seed in 1_u8..=240_u8,
        peer_seed in 1_u8..=240_u8,
        effective_from in 10_u64..1_000_u64,
        window_len in 1_u64..1_000_u64,
        topic_idx in 0_usize..3_usize,
    ) {
        let topic = ALLOWED_TOPICS[topic_idx];
        let binding = "tenant-tls-window";
        // Non-hex presenting-peer identity, as a TLS peer id would be.
        let peer_id = format!("tls-peer-{peer_suffix}");
        let effective_until = effective_from + window_len;

        let mut registry = RevocationRegistry::new();
        registry
            .apply_revocation(RevocationRecord {
                record_id: "tls-window-rev".to_owned(),
                subject: RevocationSubject::Peer(peer_id.clone()),
                effective_from,
                effective_until: Some(effective_until),
                reason: RevocationReason::PeerCompromise,
                recorded_at: 0,
            })
            .unwrap();

        // The Bridge adapter's public metadata still names the binding and
        // the allowed topic the original property targeted.
        let bridge = BridgeBatchAdmission::memory(
            binding,
            Arc::new(Mutex::new(RevocationRegistry::new())),
        );
        prop_assert_eq!(bridge.binding_id(), binding);
        prop_assert!(bridge.allows_topic(topic));

        let peer_key = PeerSigningKey::from_bytes(&[peer_seed; 32]);
        let admission = make_sync_admission(
            &peer_id,
            peer_key.verifying_key().to_bytes(),
            Arc::new(Mutex::new(registry)),
        );
        let context = AdmissionContext::new(&peer_id, binding, "admission:write").unwrap();

        let event_inside = signed_chain_event(author_seed, 0);
        let event_inside_id = *event_inside.id.as_bytes();
        // The public bridge batch codec round-trips the carried event.
        let wire = encode_batch(std::slice::from_ref(&event_inside.bytes));
        let decoded = decode_batch(&wire, &BridgeLimits::default()).unwrap();
        prop_assert_eq!(decoded, vec![event_inside.bytes.clone()]);
        let envelope = make_envelope(
            SYNC_DOMAIN,
            binding,
            &peer_id,
            &peer_key,
            &event_inside.bytes,
        );

        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();

        // Inside [effective_from, effective_until): refuse at the gate
        // without mutating the store, at both window edges.
        for (label, at) in [
            ("op-window-start", effective_from),
            ("op-window-last", effective_until - 1),
        ] {
            let denied = admission
                .admit(&mut store, op_id(label), &envelope, &context, at)
                .unwrap_err();
            prop_assert_eq!(denied.stage(), "gate");
            prop_assert_eq!(denied.class(), "policy");
            prop_assert_eq!(store.bridge_event_bytes(&event_inside_id).unwrap(), None);
        }

        // Strictly before effective_from: allowed and commits.
        let admitted_before = admission
            .admit(
                &mut store,
                op_id("op-window-before"),
                &envelope,
                &context,
                effective_from - 1,
            )
            .unwrap();
        prop_assert!(!admitted_before.is_already_committed());
        prop_assert!(committed_ingest_is_accepted(&admitted_before));

        // At effective_until (half-open upper bound): allowed again for a
        // fresh event from a distinct author.
        let event_after = signed_chain_event(author_seed.wrapping_add(1).max(1), 0);
        let envelope_after = make_envelope(
            SYNC_DOMAIN,
            binding,
            &peer_id,
            &peer_key,
            &event_after.bytes,
        );
        let admitted_after = admission
            .admit(
                &mut store,
                op_id("op-window-after"),
                &envelope_after,
                &context,
                effective_until,
            )
            .unwrap();
        prop_assert!(!admitted_after.is_already_committed());
        prop_assert!(committed_ingest_is_accepted(&admitted_after));
    }

    #[test]
    fn distinct_operation_id_commits_duplicate_while_same_operation_replays_from_ledger(
        author_seed in 1_u8..=240_u8,
        peer_seed in 1_u8..=240_u8,
        now_ms in 1_u64..100_000_u64,
    ) {
        let binding = "tenant-cross-topic";
        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();

        let event = signed_chain_event(author_seed, 0);
        let peer_key = PeerSigningKey::from_bytes(&[peer_seed; 32]);
        let peer_id = hex_encode_lower(&peer_key.verifying_key().to_bytes());
        let admission = make_sync_admission(
            &peer_id,
            peer_key.verifying_key().to_bytes(),
            Arc::new(Mutex::new(RevocationRegistry::new())),
        );
        let context = AdmissionContext::new(&peer_id, binding, "admission:write").unwrap();
        let envelope = make_envelope(SYNC_DOMAIN, binding, &peer_id, &peer_key, &event.bytes);

        let first = admission
            .admit(&mut store, op_id("op-replay-a"), &envelope, &context, now_ms)
            .unwrap();
        prop_assert!(!first.is_already_committed());
        prop_assert!(committed_ingest_is_accepted(&first));

        // Exact replay under the same operation id resolves from the
        // operation ledger without re-ingesting.
        let replay = admission
            .admit(&mut store, op_id("op-replay-a"), &envelope, &context, now_ms + 1)
            .unwrap();
        prop_assert!(replay.is_already_committed());

        // The same envelope under a distinct operation id (the public
        // analogue of the same wire batch on a distinct allowed Bridge
        // topic, which derives a distinct operation id in-crate) commits
        // as a new pipeline run whose store ingest decides Duplicate
        // (content-idempotency).
        let other = admission
            .admit(&mut store, op_id("op-replay-b"), &envelope, &context, now_ms + 2)
            .unwrap();
        prop_assert!(!other.is_already_committed());
        prop_assert!(other.is_committed());
        prop_assert!(committed_ingest_is_duplicate(&other));
    }

    #[test]
    fn durable_admission_replays_as_already_committed_across_restart(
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
        let peer_key = PeerSigningKey::from_bytes(&[peer_seed; 32]);
        let peer_id = hex_encode_lower(&peer_key.verifying_key().to_bytes());
        let context = AdmissionContext::new(&peer_id, binding, "admission:write").unwrap();
        let envelopes: Vec<Envelope> = events
            .iter()
            .map(|event| make_envelope(SYNC_DOMAIN, binding, &peer_id, &peer_key, &event.bytes))
            .collect();
        let labels = ["op-durable-a", "op-durable-b"];

        {
            // The durable Bridge adapter constructs over the same
            // directory shape and reports its binding/topic metadata.
            let bridge = BridgeBatchAdmission::durable(
                ledger_dir.path(),
                binding,
                Arc::new(Mutex::new(RevocationRegistry::new())),
            );
            prop_assert_eq!(bridge.binding_id(), binding);
            prop_assert!(bridge.allows_topic(topic));

            let first_instance = SyncAdmission::durable(
                ledger_dir.path(),
                sync_gate(&peer_id, peer_key.verifying_key().to_bytes()),
                Arc::new(AllowAllReauthorizer),
                Arc::new(Mutex::new(RevocationRegistry::new())),
            );
            for (label, envelope) in labels.iter().zip(envelopes.iter()) {
                let outcome = first_instance
                    .admit(&mut store, op_id(*label), envelope, &context, now_ms)
                    .unwrap();
                prop_assert!(!outcome.is_already_committed());
                prop_assert!(committed_ingest_is_accepted(&outcome));
            }
        }

        // Reconstruct the durable adapter from the same directory: exact
        // replay must resolve as AlreadyCommitted without re-ingesting.
        let restarted = SyncAdmission::durable(
            ledger_dir.path(),
            sync_gate(&peer_id, peer_key.verifying_key().to_bytes()),
            Arc::new(AllowAllReauthorizer),
            Arc::new(Mutex::new(RevocationRegistry::new())),
        );
        for (label, envelope) in labels.iter().zip(envelopes.iter()) {
            let replay = restarted
                .admit(&mut store, op_id(*label), envelope, &context, now_ms + 5)
                .unwrap();
            prop_assert!(replay.is_already_committed());
        }
    }

    #[test]
    fn poisoned_revocation_mutex_recovers_and_enforces_author_revocation(
        author_seed in 1_u8..=240_u8,
        peer_seed in 1_u8..=240_u8,
        now_ms in 0_u64..10_000_u64,
    ) {
        let binding = "tenant-poisoned-mutex";
        let author_key = AuthorSigningKey::from_bytes(&[author_seed; 32]);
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

        let event = signed_chain_event(author_seed, 0);
        let event_id = *event.id.as_bytes();
        let peer_key = PeerSigningKey::from_bytes(&[peer_seed; 32]);
        let peer_id = hex_encode_lower(&peer_key.verifying_key().to_bytes());
        let admission = make_sync_admission(
            &peer_id,
            peer_key.verifying_key().to_bytes(),
            shared,
        );
        let context = AdmissionContext::new(&peer_id, binding, "admission:write").unwrap();
        let envelope = make_envelope(SYNC_DOMAIN, binding, &peer_id, &peer_key, &event.bytes);

        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let rejected = admission
            .admit(&mut store, op_id("op-poisoned"), &envelope, &context, now_ms)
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
        let peer_key = PeerSigningKey::from_bytes(&[peer_seed; 32]);
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let admission = make_sync_admission(
            "peer-a",
            peer_key.verifying_key().to_bytes(),
            Arc::clone(&revocations),
        );
        let tenant = "tenant-lock-free";
        let ctx = AdmissionContext::new("peer-a", tenant, "admission:write").unwrap();

        let (domain, payload) = if use_foreign_domain {
            let valid_event = signed_chain_event(peer_seed, 0);
            (foreign_domain.as_str(), valid_event.bytes)
        } else {
            (SYNC_DOMAIN, bad_payload)
        };
        let envelope = make_envelope(domain, tenant, "peer-a", &peer_key, &payload);

        // Hold the revocation mutex across SyncAdmission::admit: carrier
        // decode must fail before touching the mutex (otherwise this
        // single-threaded call deadlocks).
        let _held_guard = revocations.lock().unwrap();
        let result = admission.admit(
            &mut store,
            op_id("op-lock-free-audit"),
            &envelope,
            &ctx,
            100,
        );
        let malformed = matches!(
            result,
            Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(_)))
        );
        prop_assert!(malformed, "expected gate Malformed rejection");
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
        peer_seed in 1_u8..=240_u8,
    ) {
        // Public Bridge metadata: the adapter names exactly the configured
        // binding, allows exactly the allowed topics, and refuses the
        // generated disallowed topic.
        let bridge = BridgeBatchAdmission::memory(
            configured_binding.clone(),
            Arc::new(Mutex::new(RevocationRegistry::new())),
        );
        prop_assert_eq!(bridge.binding_id(), configured_binding.as_str());
        for topic in ALLOWED_TOPICS {
            prop_assert!(bridge.allows_topic(topic));
        }
        prop_assert!(!bridge.allows_topic(&bad_topic));

        // The same refusal-before-mutation semantics through the public
        // sync surface: an envelope bound to one tenant presented under a
        // different authenticated tenant scope is refused at the gate.
        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let event = signed_chain_event(author_seed, 0);
        let event_id = *event.id.as_bytes();
        let peer_key = PeerSigningKey::from_bytes(&[peer_seed; 32]);
        let peer_id = hex_encode_lower(&peer_key.verifying_key().to_bytes());
        let admission = make_sync_admission(
            &peer_id,
            peer_key.verifying_key().to_bytes(),
            Arc::new(Mutex::new(RevocationRegistry::new())),
        );
        let wrong_binding = format!("{configured_binding}-{wrong_suffix}");
        let envelope = make_envelope(
            SYNC_DOMAIN,
            &configured_binding,
            &peer_id,
            &peer_key,
            &event.bytes,
        );
        let context =
            AdmissionContext::new(&peer_id, &wrong_binding, "admission:write").unwrap();
        let err = admission
            .admit(&mut store, op_id("op-wrong-binding"), &envelope, &context, 50)
            .unwrap_err();
        prop_assert_eq!(err.stage(), "gate");
        prop_assert_eq!(err.class(), "unauthorized");
        prop_assert_eq!(store.bridge_event_bytes(&event_id).unwrap(), None);
    }
}

#[test]
fn admission_domain_constants_match_contract() {
    assert_eq!(SYNC_DOMAIN, "id/sync");
    assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");
}
