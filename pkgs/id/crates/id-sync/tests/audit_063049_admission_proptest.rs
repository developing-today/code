#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based tests for [`id_sync::admission`].
//!
//! Audited target: `pkgs/id/crates/id-sync/src/admission.rs`.
//! Covers `BridgeBatchAdmission` binding/topic whitelist invariants and lazy
//! durable construction, `SyncAdmission` carrier-gate fail-closed rejection of
//! non-sync domains and malformed payloads, B02 author-revocation enforcement
//! on relayed sync carriers, and domain constant separation.

use std::sync::{Arc, Mutex};

use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_core::waiting::WaitingLimits;
use id_events::event_store::EventStore;
use id_store::admission::{
    AdmissionPipeline, MemoryOperationLedger, MemoryOutboxJournal, OperationId, Reauthorizer,
};
use id_store::chain::{ChainExt, sign};
use id_sync::admission::{
    BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN, SyncAdmission,
};
use id_sync::federation::slices::b02_key_revocation::{
    RevocationReason, RevocationRecord, RevocationRegistry, RevocationSubject,
};
use p2panda_core::SigningKey;
use proptest::prelude::*;

const TEST_TENANT: &str = "tenant-audit-063049";

struct AllowReauthorizer;

impl Reauthorizer for AllowReauthorizer {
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

fn make_sync_admission(revocations: Arc<Mutex<RevocationRegistry>>) -> SyncAdmission {
    let gate = AdmissionGate::new(
        GatePolicy::admitting([SYNC_DOMAIN.to_owned()]),
        StaticSignerDirectory::new(),
        ScopeBindingAuthorizer,
    );
    let pipeline = AdmissionPipeline::new(
        gate,
        Arc::new(AllowReauthorizer),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    SyncAdmission::new(pipeline, revocations)
}

fn make_envelope(
    domain: &str,
    key: [u8; 32],
    payload: Vec<u8>,
) -> Result<Envelope, id_core::id_shape::IdShapeError> {
    let payload_id = PayloadId::of(HashProfile::RawBlake3_256, &payload)?;
    let payload_length = u64::try_from(payload.len()).unwrap_or(u64::MAX);
    let body = Body {
        domain: domain.to_owned(),
        context: TEST_TENANT.to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "peer-audit".to_owned(),
        key,
        suite: SUITE_ED25519.to_owned(),
        payload_id,
        payload_length,
    };
    Ok(Envelope {
        body,
        payload,
        signature: [0_u8; 64],
    })
}

fn sample_chain_ext() -> ChainExt {
    ChainExt {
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
    }
}

proptest! {
    #[test]
    fn bridge_binding_and_topic_whitelist_invariants(
        binding_id in "[a-zA-Z0-9._/-]{1,32}",
        topic in "[a-zA-Z0-9/ _-]{0,24}",
    ) {
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let mem = BridgeBatchAdmission::memory(binding_id.clone(), Arc::clone(&revocations));
        prop_assert_eq!(mem.binding_id(), binding_id.as_str());

        let expected_allowed = matches!(topic.as_str(), "ws" | "http/pull" | "http/log");
        prop_assert_eq!(mem.allows_topic(&topic), expected_allowed);

        // Exact whitelist must be case-sensitive and reject surrounding whitespace.
        prop_assert!(mem.allows_topic("ws"));
        prop_assert!(mem.allows_topic("http/pull"));
        prop_assert!(mem.allows_topic("http/log"));
        prop_assert!(!mem.allows_topic("WS"));
        prop_assert!(!mem.allows_topic("HTTP/PULL"));
        prop_assert!(!mem.allows_topic(" ws"));
        prop_assert!(!mem.allows_topic("ws "));

        match tempfile::tempdir() {
            Ok(dir) => {
                let durable = BridgeBatchAdmission::durable(
                    dir.path(),
                    binding_id.clone(),
                    revocations,
                );
                prop_assert_eq!(durable.binding_id(), binding_id.as_str());
                prop_assert_eq!(durable.allows_topic(&topic), expected_allowed);
                prop_assert!(!dir.path().join("bridge-admission").exists());
            }
            Err(err) => prop_assert!(false, "tempdir failed: {err}"),
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn sync_admission_rejects_non_sync_domains_at_carrier_gate(
        domain in "[a-z0-9/_-]{0,24}".prop_filter("must not equal SYNC_DOMAIN", |d| d != SYNC_DOMAIN),
        payload in prop::collection::vec(any::<u8>(), 0..32),
        key in any::<[u8; 32]>(),
        now_ms in any::<u64>(),
    ) {
        let dir = match tempfile::tempdir() {
            Ok(d) => d,
            Err(err) => {
                prop_assert!(false, "tempdir failed: {err}");
                return Ok(());
            }
        };
        let mut store = match EventStore::open(dir.path(), WaitingLimits::default(), 0) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "EventStore::open failed: {err:#}");
                return Ok(());
            }
        };
        let envelope = match make_envelope(&domain, key, payload) {
            Ok(e) => e,
            Err(err) => {
                prop_assert!(false, "make_envelope failed: {err:?}");
                return Ok(());
            }
        };
        let context = match AdmissionContext::new("peer-audit", TEST_TENANT, "admission:write") {
            Ok(c) => c,
            Err(err) => {
                prop_assert!(false, "AdmissionContext::new failed: {err:?}");
                return Ok(());
            }
        };
        let op_id = match OperationId::new("op-domain-check") {
            Ok(id) => id,
            Err(err) => {
                prop_assert!(false, "OperationId::new failed: {err:?}");
                return Ok(());
            }
        };

        let admission = make_sync_admission(Arc::new(Mutex::new(RevocationRegistry::new())));
        match admission.admit(&mut store, op_id, &envelope, &context, now_ms) {
            Ok(outcome) => prop_assert!(false, "non-sync domain must be rejected, got {outcome:?}"),
            Err(err) => {
                prop_assert_eq!(err.stage(), "gate");
                prop_assert_eq!(err.class(), "malformed");
            }
        }
    }

    #[test]
    fn sync_admission_rejects_malformed_chain_payloads_at_carrier_gate(
        tail in prop::collection::vec(any::<u8>(), 0..48),
        key in any::<[u8; 32]>(),
        now_ms in any::<u64>(),
    ) {
        let dir = match tempfile::tempdir() {
            Ok(d) => d,
            Err(err) => {
                prop_assert!(false, "tempdir failed: {err}");
                return Ok(());
            }
        };
        let mut store = match EventStore::open(dir.path(), WaitingLimits::default(), 0) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "EventStore::open failed: {err:#}");
                return Ok(());
            }
        };

        // Prefix with 0xFF, 0xFE (invalid CBOR major/break bytes) so chain::decode always rejects.
        let mut payload = Vec::with_capacity(tail.len().saturating_add(2));
        payload.push(0xFF);
        payload.push(0xFE);
        payload.extend_from_slice(&tail);

        let envelope = match make_envelope(SYNC_DOMAIN, key, payload) {
            Ok(e) => e,
            Err(err) => {
                prop_assert!(false, "make_envelope failed: {err:?}");
                return Ok(());
            }
        };
        let context = match AdmissionContext::new("peer-audit", TEST_TENANT, "admission:write") {
            Ok(c) => c,
            Err(err) => {
                prop_assert!(false, "AdmissionContext::new failed: {err:?}");
                return Ok(());
            }
        };
        let op_id = match OperationId::new("op-payload-check") {
            Ok(id) => id,
            Err(err) => {
                prop_assert!(false, "OperationId::new failed: {err:?}");
                return Ok(());
            }
        };

        let admission = make_sync_admission(Arc::new(Mutex::new(RevocationRegistry::new())));
        match admission.admit(&mut store, op_id, &envelope, &context, now_ms) {
            Ok(outcome) => {
                prop_assert!(false, "malformed chain payload must be rejected, got {outcome:?}");
            }
            Err(err) => {
                prop_assert_eq!(err.stage(), "gate");
                prop_assert_eq!(err.class(), "malformed");
            }
        }
    }

    #[test]
    fn sync_admission_carrier_gate_blocks_revoked_author_key_when_relayed(
        author_seed in 1u8..=120u8,
        peer_seed in 121u8..=240u8,
        effective_from in 0u64..1000u64,
        delta in 0u64..1000u64,
    ) {
        let dir = match tempfile::tempdir() {
            Ok(d) => d,
            Err(err) => {
                prop_assert!(false, "tempdir failed: {err}");
                return Ok(());
            }
        };
        let mut store = match EventStore::open(dir.path(), WaitingLimits::default(), 0) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "EventStore::open failed: {err:#}");
                return Ok(());
            }
        };

        let author_key = SigningKey::from_bytes(&[author_seed; 32]);
        let peer_key = SigningKey::from_bytes(&[peer_seed; 32]);
        let event = match sign(&author_key, 0, None, None, sample_chain_ext()) {
            Ok(ev) => ev,
            Err(err) => {
                prop_assert!(false, "chain::sign failed: {err:#}");
                return Ok(());
            }
        };
        let envelope = match make_envelope(
            SYNC_DOMAIN,
            *peer_key.verifying_key().as_bytes(),
            event.bytes,
        ) {
            Ok(e) => e,
            Err(err) => {
                prop_assert!(false, "make_envelope failed: {err:?}");
                return Ok(());
            }
        };

        let mut rev = RevocationRegistry::new();
        if let Err(err) = rev.apply_revocation(RevocationRecord {
            record_id: "rev-author-063049".to_owned(),
            subject: RevocationSubject::Key(*author_key.verifying_key().as_bytes()),
            effective_from,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: 0,
        }) {
            prop_assert!(false, "apply_revocation failed: {err:?}");
            return Ok(());
        }

        let context = match AdmissionContext::new("peer-audit", TEST_TENANT, "admission:write") {
            Ok(c) => c,
            Err(err) => {
                prop_assert!(false, "AdmissionContext::new failed: {err:?}");
                return Ok(());
            }
        };
        let op_id = match OperationId::new("op-revoked-author") {
            Ok(id) => id,
            Err(err) => {
                prop_assert!(false, "OperationId::new failed: {err:?}");
                return Ok(());
            }
        };

        let admission = make_sync_admission(Arc::new(Mutex::new(rev)));
        let now_ms = effective_from.saturating_add(delta);
        match admission.admit(&mut store, op_id, &envelope, &context, now_ms) {
            Ok(outcome) => {
                prop_assert!(false, "revoked author key must be denied, got {outcome:?}");
            }
            Err(err) => {
                prop_assert_eq!(err.stage(), "gate");
                prop_assert_eq!(err.class(), "policy");
            }
        }
    }
}

#[test]
fn sync_admission_durable_construction_is_lazy_and_domains_are_distinct() {
    assert_eq!(SYNC_DOMAIN, "id/sync");
    assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");
    assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);

    if let Ok(dir) = tempfile::tempdir() {
        let gate = AdmissionGate::new(
            GatePolicy::admitting([SYNC_DOMAIN.to_owned()]),
            StaticSignerDirectory::new(),
            ScopeBindingAuthorizer,
        );
        let _durable = SyncAdmission::durable(
            dir.path(),
            gate,
            Arc::new(AllowReauthorizer),
            Arc::new(Mutex::new(RevocationRegistry::new())),
        );
        assert!(!dir.path().join("admission-ledger").exists());
        assert!(!dir.path().join("admission-outbox").exists());
    }
}
