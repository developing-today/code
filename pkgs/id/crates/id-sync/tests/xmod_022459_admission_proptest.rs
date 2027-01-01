//! Property-based integration tests for `id_sync::admission`.
//!
//! Covers `SyncAdmission::durable` restart replay persistence and outcome
//! accessors, B02 revocation `effective_from` boundary enforcement,
//! operation-id vs. content-idempotency (`Ingest::Duplicate`) separation,
//! relayed author-key vs. presenting-peer key isolation, and
//! `BridgeBatchAdmission` durable/memory metadata parity.
//!
//! Refs #10192, #17198, #17179.

#![forbid(unsafe_code)]

use std::fmt::Write as _;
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
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn make_chain_event(seed: u8, seq: u32) -> Result<Event, TestCaseError> {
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

fn open_temp_store() -> Result<(tempfile::TempDir, EventStore), TestCaseError> {
    let dir = tempfile::tempdir()
        .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
    let store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
        .map_err(|err| TestCaseError::fail(format!("EventStore::open failed: {err}")))?;
    Ok((dir, store))
}

fn make_sync_gate(peer_id: &str, peer_pub: [u8; 32]) -> AdmissionGate {
    let mut directory = StaticSignerDirectory::new();
    directory.register(peer_id.to_owned(), peer_pub);
    AdmissionGate::new(
        GatePolicy::admitting([SYNC_DOMAIN.to_owned()]),
        directory,
        ScopeBindingAuthorizer,
    )
}

fn make_memory_sync_admission(
    peer_id: &str,
    peer_pub: [u8; 32],
    revocations: Arc<Mutex<RevocationRegistry>>,
) -> SyncAdmission {
    let pipeline = AdmissionPipeline::new(
        make_sync_gate(peer_id, peer_pub),
        Arc::new(AllowAllReauthorizer),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    SyncAdmission::new(pipeline, revocations)
}

fn make_signed_envelope(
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn prop_sync_admission_durable_survives_restart_replay(
        binding in "tenant-[a-z0-9]{2,10}",
        author_seed in 1u8..120,
        peer_seed in 121u8..240,
        now_ms in 10u64..100_000,
    ) {
        let (_store_dir, mut store) = open_temp_store()?;
        let durable_dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("durable tempdir failed: {err}")))?;

        let peer_key = PeerSigningKey::from_bytes(&[peer_seed; 32]);
        let peer_pub = peer_key.verifying_key().to_bytes();
        let peer_id = hex_encode(&peer_pub);
        let event = make_chain_event(author_seed, 0)?;
        let envelope = make_signed_envelope(&binding, &peer_id, &peer_key, &event.bytes)?;
        let ctx = make_context(&binding, &peer_id)?;
        let op_id = make_op_id(&format!("durable-{author_seed}-{peer_seed}"))?;

        let first_receipt_dbg = {
            let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
            let admission = SyncAdmission::durable(
                durable_dir.path(),
                make_sync_gate(&peer_id, peer_pub),
                Arc::new(AllowAllReauthorizer),
                revocations,
            );
            let outcome = admission
                .admit(&mut store, op_id.clone(), &envelope, &ctx, now_ms)
                .map_err(|err| TestCaseError::fail(format!("first durable admit failed: {err:?}")))?;
            prop_assert!(outcome.is_committed());
            prop_assert!(!outcome.is_already_committed());
            prop_assert_eq!(outcome.pending_outbox_count(), 0);
            format!("{:?}", outcome.receipt())
        };

        // Re-open durable admission on the same directory and replay the same op_id.
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let reopened = SyncAdmission::durable(
            durable_dir.path(),
            make_sync_gate(&peer_id, peer_pub),
            Arc::new(AllowAllReauthorizer),
            revocations,
        );
        let replay = reopened
            .admit(&mut store, op_id, &envelope, &ctx, now_ms.saturating_add(1))
            .map_err(|err| TestCaseError::fail(format!("reopened replay failed: {err:?}")))?;
        prop_assert!(!replay.is_committed());
        prop_assert!(replay.is_already_committed());
        prop_assert_eq!(replay.pending_outbox_count(), 0);
        prop_assert_eq!(format!("{:?}", replay.receipt()), first_receipt_dbg);
    }

    #[test]
    fn prop_revocation_effective_from_boundary_enforced(
        binding in "tenant-[a-z0-9]{2,10}",
        author_seed in 1u8..120,
        peer_seed in 121u8..240,
        effective_from in 10u64..100_000,
        after_delta in 0u64..10_000,
    ) {
        let (_store_dir, mut store) = open_temp_store()?;
        let peer_key = PeerSigningKey::from_bytes(&[peer_seed; 32]);
        let peer_pub = peer_key.verifying_key().to_bytes();
        let peer_id = hex_encode(&peer_pub);

        let author_key = AuthorSigningKey::from_bytes(&[author_seed; 32]);
        let mut registry = RevocationRegistry::new();
        registry
            .apply_revocation(RevocationRecord {
                record_id: format!("rev-boundary-{author_seed}"),
                subject: RevocationSubject::Key(*author_key.verifying_key().as_bytes()),
                effective_from,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: 0,
            })
            .map_err(|err| TestCaseError::fail(format!("apply_revocation failed: {err:?}")))?;

        let admission = make_memory_sync_admission(
            &peer_id,
            peer_pub,
            Arc::new(Mutex::new(registry)),
        );
        let event = make_chain_event(author_seed, 0)?;
        let envelope = make_signed_envelope(&binding, &peer_id, &peer_key, &event.bytes)?;
        let ctx = make_context(&binding, &peer_id)?;

        // Strictly before effective_from: admitted.
        let before_op = make_op_id("before-effective")?;
        let before = admission
            .admit(&mut store, before_op, &envelope, &ctx, effective_from - 1)
            .map_err(|err| TestCaseError::fail(format!("pre-revocation admit failed: {err:?}")))?;
        prop_assert!(before.is_committed());

        // At effective_from: refused at carrier gate.
        let at_op = make_op_id("at-effective")?;
        let at_res = admission.admit(&mut store, at_op, &envelope, &ctx, effective_from);
        let at_err = match at_res {
            Err(err) => err,
            Ok(_) => return Err(TestCaseError::fail("expected refusal at effective_from")),
        };
        prop_assert_eq!(at_err.stage(), "gate");
        prop_assert_eq!(at_err.class(), "policy");

        // At effective_from + after_delta: also refused at carrier gate.
        let after_op = make_op_id("after-effective")?;
        let after_res = admission.admit(
            &mut store,
            after_op,
            &envelope,
            &ctx,
            effective_from.saturating_add(after_delta),
        );
        let after_err = match after_res {
            Err(err) => err,
            Ok(_) => return Err(TestCaseError::fail("expected refusal after effective_from")),
        };
        prop_assert_eq!(after_err.stage(), "gate");
        prop_assert_eq!(after_err.class(), "policy");
    }

    #[test]
    fn prop_distinct_op_id_same_event_commits_duplicate_ingest(
        binding in "tenant-[a-z0-9]{2,10}",
        author_seed in 1u8..120,
        peer_seed in 121u8..240,
        now_ms in 10u64..100_000,
    ) {
        let (_store_dir, mut store) = open_temp_store()?;
        let peer_key = PeerSigningKey::from_bytes(&[peer_seed; 32]);
        let peer_pub = peer_key.verifying_key().to_bytes();
        let peer_id = hex_encode(&peer_pub);
        let admission = make_memory_sync_admission(
            &peer_id,
            peer_pub,
            Arc::new(Mutex::new(RevocationRegistry::new())),
        );
        let event = make_chain_event(author_seed, 0)?;
        let envelope = make_signed_envelope(&binding, &peer_id, &peer_key, &event.bytes)?;
        let ctx = make_context(&binding, &peer_id)?;

        let op1 = make_op_id("op-first")?;
        let first = admission
            .admit(&mut store, op1, &envelope, &ctx, now_ms)
            .map_err(|err| TestCaseError::fail(format!("first admit failed: {err:?}")))?;
        prop_assert!(first.is_committed());

        let op2 = make_op_id("op-second")?;
        let second = admission
            .admit(&mut store, op2, &envelope, &ctx, now_ms.saturating_add(1))
            .map_err(|err| TestCaseError::fail(format!("second admit failed: {err:?}")))?;
        match second {
            SyncAdmissionOutcome::Committed { ingest, .. } => {
                let is_duplicate = matches!(ingest, Ingest::Duplicate { .. });
                prop_assert!(is_duplicate);
            }
            SyncAdmissionOutcome::AlreadyCommitted { .. } => {
                return Err(TestCaseError::fail(
                    "distinct operation_id must commit as Ingest::Duplicate rather than AlreadyCommitted",
                ));
            }
        }
    }

    #[test]
    fn prop_relayed_revoked_author_does_not_block_healthy_peer_self_event(
        binding in "tenant-[a-z0-9]{2,10}",
        author_seed in 1u8..120,
        peer_seed in 121u8..240,
        now_ms in 10u64..100_000,
    ) {
        let (_store_dir, mut store) = open_temp_store()?;
        let peer_key = PeerSigningKey::from_bytes(&[peer_seed; 32]);
        let peer_pub = peer_key.verifying_key().to_bytes();
        let peer_id = hex_encode(&peer_pub);

        let revoked_author_key = AuthorSigningKey::from_bytes(&[author_seed; 32]);
        let mut registry = RevocationRegistry::new();
        registry
            .apply_revocation(RevocationRecord {
                record_id: format!("rev-author-{author_seed}"),
                subject: RevocationSubject::Key(*revoked_author_key.verifying_key().as_bytes()),
                effective_from: 0,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: 0,
            })
            .map_err(|err| TestCaseError::fail(format!("apply_revocation failed: {err:?}")))?;

        let admission = make_memory_sync_admission(
            &peer_id,
            peer_pub,
            Arc::new(Mutex::new(registry)),
        );
        let ctx = make_context(&binding, &peer_id)?;

        // Relayed event from the revoked author must be refused.
        let revoked_event = make_chain_event(author_seed, 0)?;
        let revoked_env = make_signed_envelope(&binding, &peer_id, &peer_key, &revoked_event.bytes)?;
        let revoked_res = admission.admit(&mut store, make_op_id("relayed-revoked")?, &revoked_env, &ctx, now_ms);
        let revoked_err = match revoked_res {
            Err(err) => err,
            Ok(_) => return Err(TestCaseError::fail("expected refusal for revoked relayed author")),
        };
        prop_assert_eq!(revoked_err.stage(), "gate");
        prop_assert_eq!(revoked_err.class(), "policy");

        // Self-authored event from the healthy peer must still be admitted.
        let own_event = make_chain_event(peer_seed, 0)?;
        let own_env = make_signed_envelope(&binding, &peer_id, &peer_key, &own_event.bytes)?;
        let own_outcome = admission
            .admit(&mut store, make_op_id("self-authored")?, &own_env, &ctx, now_ms)
            .map_err(|err| TestCaseError::fail(format!("healthy peer self-event failed: {err:?}")))?;
        prop_assert!(own_outcome.is_committed());
    }

    #[test]
    fn prop_bridge_batch_admission_durable_and_memory_metadata_parity(
        binding in "tenant-[a-z0-9]{2,12}",
        topic in "[a-z0-9/_-]{0,16}",
    ) {
        prop_assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");
        prop_assert_eq!(SYNC_DOMAIN, "id/sync");

        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let mem = BridgeBatchAdmission::memory(binding.clone(), Arc::clone(&revocations));
        let dur = BridgeBatchAdmission::durable(dir.path(), binding.clone(), revocations);

        let expected_allowed = matches!(topic.as_str(), "ws" | "http/pull" | "http/log");
        prop_assert_eq!(mem.binding_id(), binding.as_str());
        prop_assert_eq!(dur.binding_id(), binding.as_str());
        prop_assert_eq!(mem.allows_topic(&topic), expected_allowed);
        prop_assert_eq!(dur.allows_topic(&topic), expected_allowed);
        prop_assert_eq!(format!("{mem:?}"), format!("{dur:?}"));
    }
}
