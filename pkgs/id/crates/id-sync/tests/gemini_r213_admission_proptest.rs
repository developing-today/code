//! Property-based tests for `id_sync::admission` (Refs #10192, Refs #17198, Refs #17179).
//!
//! Verifies multi-author commit and exact-replay idempotency, fail-closed
//! refusal of revoked authors, disabled presenting peers, and tampered
//! payloads without mutating the backing `EventStore`, plus durable
//! adapter construction and metadata invariants.
//!
//! Note: `VerifiedBridgeBatchReceipt::after_authenticated_transport` is
//! `pub(crate)` by design (unforgeable outside `id-sync`; see
//! `src/bridge.rs`), so the direct `BridgeBatchAdmission::admit` proptests
//! live in-crate under `id_sync::admission::tests::proptests`. This
//! integration test replicates the same admission semantics through the
//! public `SyncAdmission` surface (the established pattern in
//! `xmod_r49_b22_admission_proptest.rs`) and exercises the public
//! `BridgeBatchAdmission` construction/metadata and bridge batch codec.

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
    AdmissionPipeline, MemoryOperationLedger, MemoryOutboxJournal, OperationId, Reauthorizer,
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

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn make_event(seed: u8, seq: u32) -> Result<Event, TestCaseError> {
    let key = AuthorSigningKey::from_bytes(&[seed; 32]);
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
    sign(&key, seq, None, None, ext)
        .map_err(|err| TestCaseError::fail(format!("chain::sign failed: {err}")))
}

fn open_store() -> Result<(tempfile::TempDir, EventStore), TestCaseError> {
    let dir = tempfile::tempdir()
        .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
    let store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
        .map_err(|err| TestCaseError::fail(format!("EventStore::open failed: {err}")))?;
    Ok((dir, store))
}

fn binding_name() -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::char::range('a', 'z'), 4..16)
        .prop_map(|chars| format!("tenant-{}", chars.into_iter().collect::<String>()))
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
    binding: &str,
    peer_id: &str,
    peer_key: &PeerSigningKey,
    payload: &[u8],
) -> Result<Envelope, TestCaseError> {
    let body = Body {
        domain: SYNC_DOMAIN.to_owned(),
        context: binding.to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: peer_id.to_owned(),
        key: peer_key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(HashProfile::RawBlake3_256, payload)
            .map_err(|err| TestCaseError::fail(format!("PayloadId::of failed: {err}")))?,
        payload_length: u64::try_from(payload.len()).unwrap_or(u64::MAX),
    };
    Envelope::sign(body, payload.to_vec(), peer_key)
        .map_err(|err| TestCaseError::fail(format!("Envelope::sign failed: {err:?}")))
}

fn make_context(binding: &str, peer_id: &str) -> Result<AdmissionContext, TestCaseError> {
    AdmissionContext::new(peer_id, binding, "admission:write")
        .map_err(|err| TestCaseError::fail(format!("AdmissionContext::new failed: {err:?}")))
}

fn make_op_id(label: &str) -> Result<OperationId, TestCaseError> {
    OperationId::new(label.to_owned())
        .map_err(|err| TestCaseError::fail(format!("OperationId::new failed: {err:?}")))
}

fn stored_bytes(store: &EventStore, event: &Event) -> Result<Option<Vec<u8>>, TestCaseError> {
    store
        .bridge_event_bytes(event.id.as_bytes())
        .map_err(|err| TestCaseError::fail(format!("bridge_event_bytes failed: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn sync_admission_commits_and_replays_idempotently_across_authors(
        binding in binding_name(),
        author_seeds in proptest::collection::btree_set(1u8..200, 1..=3),
        peer_seed in 201u8..250,
        now_ms in 100u64..100_000,
    ) {
        prop_assert_eq!(SYNC_DOMAIN, "id/sync");
        prop_assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");

        let (_dir, mut store) = open_store()?;
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let bridge = BridgeBatchAdmission::memory(binding.clone(), Arc::clone(&revocations));
        prop_assert_eq!(bridge.binding_id(), binding.as_str());
        prop_assert!(bridge.allows_topic("http/pull"));
        let bridge_dbg = format!("{bridge:?}");
        let bridge_dbg_ok =
            bridge_dbg.contains("BridgeBatchAdmission") && bridge_dbg.contains(&binding);
        prop_assert!(bridge_dbg_ok);

        let peer_key = PeerSigningKey::from_bytes(&[peer_seed; 32]);
        let peer_pub = peer_key.verifying_key().to_bytes();
        let peer_id = hex_encode(&peer_pub);
        let admission = make_sync_admission(&peer_id, peer_pub, revocations);
        let context = make_context(&binding, &peer_id)?;

        // The public bridge batch codec round-trips the multi-author batch.
        let mut events = Vec::new();
        for seed in &author_seeds {
            events.push(make_event(*seed, 0)?);
        }
        let event_bytes: Vec<Vec<u8>> =
            events.iter().map(|event| event.bytes.clone()).collect();
        let wire = encode_batch(&event_bytes);
        let decoded = decode_batch(&wire, &BridgeLimits::default())
            .map_err(|err| TestCaseError::fail(format!("decode_batch failed: {err}")))?;
        prop_assert_eq!(decoded, event_bytes);

        // Each author's event commits once, presented by the peer.
        let mut admitted = Vec::new();
        for (seed, event) in author_seeds.iter().zip(events.iter()) {
            let envelope = make_envelope(&binding, &peer_id, &peer_key, &event.bytes)?;
            let op_id = make_op_id(&format!("op-r213-{binding}-{seed}-{peer_seed}"))?;
            let first = admission
                .admit(&mut store, op_id.clone(), &envelope, &context, now_ms)
                .map_err(|err| TestCaseError::fail(format!("first admit failed: {err:?}")))?;
            prop_assert!(first.is_committed());
            prop_assert!(!first.is_already_committed());
            let accepted = matches!(
                first,
                SyncAdmissionOutcome::Committed {
                    ingest: Ingest::Accepted { .. },
                    ..
                }
            );
            prop_assert!(accepted);
            admitted.push((op_id, envelope));
        }

        // Exact replay of every operation is idempotent via the ledger.
        for (op_id, envelope) in &admitted {
            let replay = admission
                .admit(&mut store, op_id.clone(), envelope, &context, now_ms + 1)
                .map_err(|err| TestCaseError::fail(format!("replay admit failed: {err:?}")))?;
            prop_assert!(replay.is_already_committed());
            prop_assert!(!replay.is_committed());
        }

        for event in &events {
            let stored = stored_bytes(&store, event)?;
            prop_assert_eq!(stored, Some(event.bytes.clone()));
        }
    }

    #[test]
    fn sync_admission_refuses_revoked_author_without_store_mutation(
        binding in binding_name(),
        author_seed in 1u8..120,
        peer_seed in 121u8..250,
        now_ms in 10u64..10_000,
    ) {
        let (_dir, mut store) = open_store()?;
        let author = AuthorSigningKey::from_bytes(&[author_seed; 32]);
        let event = make_event(author_seed, 0)?;

        let mut registry = RevocationRegistry::new();
        registry
            .apply_revocation(RevocationRecord {
                record_id: format!("rev-{author_seed}"),
                subject: RevocationSubject::Key(*author.verifying_key().as_bytes()),
                effective_from: 0,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: 0,
            })
            .map_err(|err| TestCaseError::fail(format!("apply_revocation failed: {err:?}")))?;

        let peer_key = PeerSigningKey::from_bytes(&[peer_seed; 32]);
        let peer_pub = peer_key.verifying_key().to_bytes();
        let peer_id = hex_encode(&peer_pub);
        let admission =
            make_sync_admission(&peer_id, peer_pub, Arc::new(Mutex::new(registry)));
        let context = make_context(&binding, &peer_id)?;
        let envelope = make_envelope(&binding, &peer_id, &peer_key, &event.bytes)?;
        let op_id = make_op_id(&format!("op-r213-rev-{binding}-{author_seed}-{peer_seed}"))?;

        let res = admission.admit(&mut store, op_id, &envelope, &context, now_ms);
        prop_assert!(res.is_err());

        let stored = stored_bytes(&store, &event)?;
        prop_assert_eq!(stored, None);
    }

    #[test]
    fn sync_admission_refuses_disabled_peer_and_tampered_payload_without_mutation(
        binding in binding_name(),
        author_seed in 1u8..120,
        peer_seed in 121u8..250,
        now_ms in 10u64..10_000,
        garbage in proptest::collection::vec(any::<u8>(), 1..64),
    ) {
        let (_dir, mut store) = open_store()?;
        let event = make_event(author_seed, 0)?;
        let peer_key = PeerSigningKey::from_bytes(&[peer_seed; 32]);
        let peer_pub = peer_key.verifying_key().to_bytes();
        let peer_id = hex_encode(&peer_pub);
        let context = make_context(&binding, &peer_id)?;
        let envelope = make_envelope(&binding, &peer_id, &peer_key, &event.bytes)?;

        // 1. Disabled presenting peer is refused before store mutation.
        let mut disabled_reg = RevocationRegistry::new();
        disabled_reg
            .apply_revocation(RevocationRecord {
                record_id: format!("peer-{peer_seed}"),
                subject: RevocationSubject::Peer(peer_id.clone()),
                effective_from: 0,
                effective_until: None,
                reason: RevocationReason::PeerCompromise,
                recorded_at: 0,
            })
            .map_err(|err| TestCaseError::fail(format!("apply_revocation failed: {err:?}")))?;
        let disabled_adm =
            make_sync_admission(&peer_id, peer_pub, Arc::new(Mutex::new(disabled_reg)));
        let disabled_op =
            make_op_id(&format!("op-r213-peer-{binding}-{author_seed}-{peer_seed}"))?;
        let disabled_res =
            disabled_adm.admit(&mut store, disabled_op, &envelope, &context, now_ms);
        prop_assert!(disabled_res.is_err());

        // 2. Durable adapters construct, and a tampered payload (valid
        // envelope over bytes that are not a canonical chain event) is
        // refused by the carrier gate.
        let durable_dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("durable tempdir failed: {err}")))?;
        let bridge_durable = BridgeBatchAdmission::durable(
            durable_dir.path(),
            binding.clone(),
            Arc::new(Mutex::new(RevocationRegistry::new())),
        );
        prop_assert_eq!(bridge_durable.binding_id(), binding.as_str());
        prop_assert!(bridge_durable.allows_topic("http/pull"));
        let durable_adm = SyncAdmission::durable(
            durable_dir.path(),
            sync_gate(&peer_id, peer_pub),
            Arc::new(AllowAllReauthorizer),
            Arc::new(Mutex::new(RevocationRegistry::new())),
        );
        let mut tampered = event.bytes.clone();
        tampered.extend_from_slice(&garbage);
        let tampered_envelope = make_envelope(&binding, &peer_id, &peer_key, &tampered)?;
        let tampered_op =
            make_op_id(&format!("op-r213-tamper-{binding}-{author_seed}-{peer_seed}"))?;
        let tampered_res =
            durable_adm.admit(&mut store, tampered_op, &tampered_envelope, &context, now_ms);
        prop_assert!(tampered_res.is_err());

        let stored = stored_bytes(&store, &event)?;
        prop_assert_eq!(stored, None);
    }
}
