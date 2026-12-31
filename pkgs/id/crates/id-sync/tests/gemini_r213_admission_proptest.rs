//! Property-based tests for `id_sync::admission` (Refs #10192, Refs #17198, Refs #17179).
//!
//! Verifies `BridgeBatchAdmission` multi-author batch commit and exact-replay
//! idempotency, fail-closed refusal of revoked authors, disabled presenting
//! peers, tampered receipts, and malformed wire batches without mutating the
//! backing `EventStore`, plus durable ledger/outbox construction and metadata
//! invariants.

use std::sync::{Arc, Mutex};

use id_core::waiting::WaitingLimits;
use id_events::event_store::{EventStore, Ingest};
use id_store::admission::PipelineOutcome;
use id_store::chain::{ChainExt, Event, sign};
use id_sync::admission::{BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN};
use id_sync::bridge::{BridgeStore, VerifiedBridgeBatchReceipt, encode_batch};
use id_sync::federation::slices::b02_key_revocation::{
    RevocationReason, RevocationRecord, RevocationRegistry, RevocationSubject,
};
use p2panda_core::SigningKey;
use proptest::prelude::*;

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn make_event(seed: u8, seq: u64) -> Result<Event, TestCaseError> {
    let key = SigningKey::from_bytes(&[seed; 32]);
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn bridge_batch_commits_and_replays_idempotently_across_authors(
        binding in binding_name(),
        author_seeds in proptest::collection::btree_set(1u8..200, 1..=3),
        peer_seed in 201u8..250,
        now_ms in 100u64..100_000,
    ) {
        prop_assert_eq!(SYNC_DOMAIN, "id/sync");
        prop_assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");

        let (_dir, mut store) = open_store()?;
        let admission = BridgeBatchAdmission::memory(
            binding.clone(),
            Arc::new(Mutex::new(RevocationRegistry::new())),
        );
        prop_assert_eq!(admission.binding_id(), binding.as_str());
        prop_assert!(admission.allows_topic("http/pull"));
        prop_assert!(!format!("{admission:?}").is_empty());

        let mut events = Vec::new();
        for seed in author_seeds {
            events.push(make_event(seed, 0)?);
        }
        let wire = encode_batch(
            &events
                .iter()
                .map(|event| event.bytes.clone())
                .collect::<Vec<_>>(),
        );
        let peer = SigningKey::from_bytes(&[peer_seed; 32]);
        let peer_id = hex_encode(peer.verifying_key().as_bytes());
        let receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
            &binding,
            &peer_id,
            "http/pull",
            &wire,
        );

        let first = admission
            .admit(&mut store, &receipt, &binding, "http/pull", &wire, now_ms)
            .map_err(|err| TestCaseError::fail(format!("first admit failed: {err:?}")))?;
        prop_assert!(matches!(first.pipeline, PipelineOutcome::Committed { .. }));
        prop_assert!(!first.is_already_committed());
        prop_assert_eq!(first.ingest_count(), events.len());
        prop_assert!(
            first
                .ingest
                .iter()
                .all(|outcome| matches!(outcome, Ingest::Accepted { .. }))
        );

        // Exact replay is idempotent via the operation ledger.
        let replay = admission
            .admit(&mut store, &receipt, &binding, "http/pull", &wire, now_ms + 1)
            .map_err(|err| TestCaseError::fail(format!("replay admit failed: {err:?}")))?;
        prop_assert!(replay.is_already_committed());
        prop_assert_eq!(replay.ingest_count(), events.len());
        prop_assert!(
            replay
                .ingest
                .iter()
                .all(|outcome| matches!(outcome, Ingest::Duplicate { .. }))
        );

        for event in &events {
            let stored = store
                .bridge_event_bytes(event.id.as_bytes())
                .map_err(|err| TestCaseError::fail(format!("bridge_event_bytes failed: {err}")))?;
            prop_assert_eq!(stored, Some(event.bytes.clone()));
        }
    }

    #[test]
    fn bridge_batch_refuses_revoked_author_without_store_mutation(
        binding in binding_name(),
        author_seed in 1u8..120,
        peer_seed in 121u8..250,
        now_ms in 10u64..10_000,
    ) {
        let (_dir, mut store) = open_store()?;
        let author = SigningKey::from_bytes(&[author_seed; 32]);
        let event = make_event(author_seed, 0)?;
        let wire = encode_batch(&[event.bytes.clone()]);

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

        let admission = BridgeBatchAdmission::memory(binding.clone(), Arc::new(Mutex::new(registry)));
        let peer = SigningKey::from_bytes(&[peer_seed; 32]);
        let peer_id = hex_encode(peer.verifying_key().as_bytes());
        let receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
            &binding,
            &peer_id,
            "http/pull",
            &wire,
        );

        let res = admission.admit(&mut store, &receipt, &binding, "http/pull", &wire, now_ms);
        prop_assert!(res.is_err());

        let stored = store
            .bridge_event_bytes(event.id.as_bytes())
            .map_err(|err| TestCaseError::fail(format!("bridge_event_bytes failed: {err}")))?;
        prop_assert_eq!(stored, None);
    }

    #[test]
    fn bridge_batch_refuses_disabled_peer_and_tampered_wire_without_mutation(
        binding in binding_name(),
        author_seed in 1u8..120,
        peer_seed in 121u8..250,
        now_ms in 10u64..10_000,
        garbage in proptest::collection::vec(any::<u8>(), 1..64),
    ) {
        let (_dir, mut store) = open_store()?;
        let event = make_event(author_seed, 0)?;
        let wire = encode_batch(&[event.bytes.clone()]);
        let peer = SigningKey::from_bytes(&[peer_seed; 32]);
        let peer_id = hex_encode(peer.verifying_key().as_bytes());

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
            BridgeBatchAdmission::memory(binding.clone(), Arc::new(Mutex::new(disabled_reg)));
        let receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
            &binding,
            &peer_id,
            "http/pull",
            &wire,
        );
        prop_assert!(
            disabled_adm
                .admit(&mut store, &receipt, &binding, "http/pull", &wire, now_ms)
                .is_err()
        );

        // 2. Durable adapter refuses tampered wire bytes that do not match the receipt.
        let durable_dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("durable tempdir failed: {err}")))?;
        let durable_adm = BridgeBatchAdmission::durable(
            durable_dir.path(),
            binding.clone(),
            Arc::new(Mutex::new(RevocationRegistry::new())),
        );
        let mut tampered = wire.clone();
        tampered.extend_from_slice(&garbage);
        prop_assert!(
            durable_adm
                .admit(&mut store, &receipt, &binding, "http/pull", &tampered, now_ms)
                .is_err()
        );

        let stored = store
            .bridge_event_bytes(event.id.as_bytes())
            .map_err(|err| TestCaseError::fail(format!("bridge_event_bytes failed: {err}")))?;
        prop_assert_eq!(stored, None);
    }
}
