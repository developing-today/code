//! Property-based tests for `id_sync::admission` (`SyncAdmission` and
//! `BridgeBatchAdmission` `Debug` formatting, carrier/policy gate refusals,
//! and B02 revocation/idempotency invariants).

use std::sync::{Arc, Mutex};

use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::waiting::WaitingLimits;
use id_events::event_store::{EventStore, Ingest};
use id_store::admission::{
    AdmissionPipeline, MemoryOperationLedger, MemoryOutboxJournal, PipelineOutcome, Reauthorizer,
};
use id_store::chain::{ChainExt, Event, sign};
use id_sync::admission::{BridgeBatchAdmission, SYNC_DOMAIN, SyncAdmission};
use id_sync::bridge::{VerifiedBridgeBatchReceipt, encode_batch};
use id_sync::federation::slices::b02_key_revocation::{
    RevocationReason, RevocationRecord, RevocationRegistry, RevocationSubject,
};
use p2panda_core::SigningKey;
use proptest::prelude::*;

struct TestAllowReauthorizer;

impl Reauthorizer for TestAllowReauthorizer {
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

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn signed_chain_event(seed: u8) -> Result<Event, TestCaseError> {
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
    sign(&key, 0, None, None, ext)
        .map_err(|err| TestCaseError::fail(format!("chain event sign failed: {err}")))
}

fn binding_strategy() -> impl Strategy<Value = String> {
    "tenant-[a-z0-9]{1,12}"
}

fn allowed_topic_strategy() -> impl Strategy<Value = &'static str> {
    prop_oneof![Just("ws"), Just("http/pull"), Just("http/log")]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn admission_adapters_format_debug_without_locking_revocations(
        binding_id in binding_strategy(),
    ) {
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let bridge = BridgeBatchAdmission::memory(binding_id.clone(), Arc::clone(&revocations));
        let bridge_dbg = format!("{bridge:?}");
        prop_assert!(bridge_dbg.contains("BridgeBatchAdmission"));
        prop_assert!(bridge_dbg.contains(&binding_id));

        let gate = AdmissionGate::new(
            GatePolicy::admitting([SYNC_DOMAIN.to_owned()]),
            StaticSignerDirectory::new(),
            ScopeBindingAuthorizer,
        );
        let pipeline = AdmissionPipeline::new(
            gate,
            Arc::new(TestAllowReauthorizer),
            Arc::new(MemoryOperationLedger::new()),
            Arc::new(MemoryOutboxJournal::new()),
        );
        let sync = SyncAdmission::new(pipeline, revocations);
        let sync_dbg = format!("{sync:?}");
        prop_assert!(sync_dbg.contains("SyncAdmission"));
    }

    #[test]
    fn bridge_admission_rejects_unauthorized_topic_or_mismatched_binding(
        binding_id in binding_strategy(),
        other_suffix in "[a-z0-9]{1,6}",
        bad_topic in "custom/[a-z]{1,8}",
        peer_seed in 1_u8..=250,
        author_seed in 1_u8..=250,
    ) {
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
            .map_err(|err| TestCaseError::fail(format!("EventStore::open failed: {err}")))?;
        let admission = BridgeBatchAdmission::memory(
            binding_id.clone(),
            Arc::new(Mutex::new(RevocationRegistry::new())),
        );
        let event = signed_chain_event(author_seed)?;
        let wire = encode_batch(&[event.bytes]);
        let peer = SigningKey::from_bytes(&[peer_seed; 32]);
        let peer_id = hex_lower(peer.verifying_key().as_bytes());

        // Unauthorized topic is rejected at the policy gate.
        let bad_topic_receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
            &binding_id,
            &peer_id,
            &bad_topic,
            &wire,
        );
        let err = admission.admit(&mut store, &bad_topic_receipt, &binding_id, &bad_topic, &wire, 10);
        let Ok(()) = (match err {
            Err(rejection) => {
                prop_assert_eq!(rejection.stage(), "gate");
                prop_assert_eq!(rejection.class(), "policy");
                Ok(())
            }
            Ok(_) => Err(TestCaseError::fail("expected policy gate refusal for unauthorized topic")),
        }) else {
            return Err(TestCaseError::fail("topic refusal assertion failed"));
        };

        // Mismatched binding is rejected at the policy gate.
        let other_binding = format!("{binding_id}-{other_suffix}");
        let bad_binding_receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
            &other_binding,
            &peer_id,
            "http/pull",
            &wire,
        );
        let err = admission.admit(
            &mut store,
            &bad_binding_receipt,
            &other_binding,
            "http/pull",
            &wire,
            10,
        );
        match err {
            Err(rejection) => {
                prop_assert_eq!(rejection.stage(), "gate");
                prop_assert_eq!(rejection.class(), "policy");
            }
            Ok(_) => {
                return Err(TestCaseError::fail("expected policy gate refusal for mismatched binding"));
            }
        }
    }

    #[test]
    fn bridge_admission_rejects_malformed_wire_batch_even_with_valid_receipt(
        binding_id in binding_strategy(),
        topic in allowed_topic_strategy(),
        peer_seed in 1_u8..=250,
        junk in prop::collection::vec(any::<u8>(), 1..=24),
    ) {
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
            .map_err(|err| TestCaseError::fail(format!("EventStore::open failed: {err}")))?;
        let admission = BridgeBatchAdmission::memory(
            binding_id.clone(),
            Arc::new(Mutex::new(RevocationRegistry::new())),
        );
        let peer = SigningKey::from_bytes(&[peer_seed; 32]);
        let peer_id = hex_lower(peer.verifying_key().as_bytes());
        // Prefix with a truncated/impossible length so decode_batch always fails.
        let mut bad_wire = vec![0xff_u8, 0xff, 0xff, 0xff];
        bad_wire.extend_from_slice(&junk);
        let receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
            &binding_id,
            &peer_id,
            topic,
            &bad_wire,
        );
        match admission.admit(&mut store, &receipt, &binding_id, topic, &bad_wire, 10) {
            Err(rejection) => {
                prop_assert_eq!(rejection.stage(), "gate");
                prop_assert_eq!(rejection.class(), "malformed");
            }
            Ok(_) => {
                return Err(TestCaseError::fail("expected malformed gate refusal for corrupt wire batch"));
            }
        }
    }

    #[test]
    fn bridge_admission_commits_idempotently_and_blocks_revoked_authors(
        binding_id in binding_strategy(),
        topic in allowed_topic_strategy(),
        peer_seed in 1_u8..=120,
        author_seed in 121_u8..=250,
        now_ms in 10_u64..10_000,
    ) {
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
            .map_err(|err| TestCaseError::fail(format!("EventStore::open failed: {err}")))?;

        let event = signed_chain_event(author_seed)?;
        let author_key = *event.header.verifying_key.as_bytes();
        let wire = encode_batch(&[event.bytes]);
        let peer = SigningKey::from_bytes(&[peer_seed; 32]);
        let peer_id = hex_lower(peer.verifying_key().as_bytes());
        let receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
            &binding_id,
            &peer_id,
            topic,
            &wire,
        );

        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let admission = BridgeBatchAdmission::memory(binding_id.clone(), Arc::clone(&revocations));

        let first = admission
            .admit(&mut store, &receipt, &binding_id, topic, &wire, now_ms)
            .map_err(|err| TestCaseError::fail(format!("first admit failed: {err:?}")))?;
        prop_assert!(matches!(first.pipeline, PipelineOutcome::Committed { .. }));
        prop_assert_eq!(first.ingest.len(), 1);
        prop_assert!(matches!(first.ingest.first(), Some(Ingest::Accepted { .. })));

        // Exact replay resolves as AlreadyCommitted without re-ingesting.
        let replay = admission
            .admit(&mut store, &receipt, &binding_id, topic, &wire, now_ms)
            .map_err(|err| TestCaseError::fail(format!("replay admit failed: {err:?}")))?;
        prop_assert!(matches!(replay.pipeline, PipelineOutcome::AlreadyCommitted { .. }));

        // Fresh adapter with the author's key revoked at effective_from <= now_ms refuses at gate.
        let mut revoked_reg = RevocationRegistry::new();
        revoked_reg
            .apply_revocation(RevocationRecord {
                record_id: "rev-author".to_owned(),
                subject: RevocationSubject::Key(author_key),
                effective_from: 0,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: 0,
            })
            .map_err(|err| TestCaseError::fail(format!("apply_revocation failed: {err:?}")))?;
        let revoked_admission = BridgeBatchAdmission::memory(
            binding_id.clone(),
            Arc::new(Mutex::new(revoked_reg)),
        );
        match revoked_admission.admit(&mut store, &receipt, &binding_id, topic, &wire, now_ms) {
            Err(rejection) => {
                prop_assert_eq!(rejection.stage(), "gate");
                prop_assert_eq!(rejection.class(), "policy");
            }
            Ok(_) => {
                return Err(TestCaseError::fail("expected policy gate refusal for revoked author"));
            }
        }
    }
}
