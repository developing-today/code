#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::missing_panics_doc,
    missing_docs
)]
//! Property-based tests for `id_sync::admission` (`SyncAdmission` carrier gate,
//! B02 revocation enforcement for author keys, envelope keys, and presenting peers,
//! durable construction, and `BridgeBatchAdmission` binding/topic invariants).
//!
//! Refs #10192.

use std::fmt::Write as _;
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
    AdmissionPipeline, LifecycleRejection, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    Reauthorizer,
};
use id_store::chain::{ChainExt, Event, sign};
use id_sync::admission::{
    BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN, SyncAdmission,
};
use id_sync::federation::slices::b02_key_revocation::{
    RevocationReason, RevocationRecord, RevocationRegistry, RevocationSubject,
};
use p2panda_core::SigningKey;
use proptest::prelude::*;

const ALLOWED_BRIDGE_TOPICS: [&str; 3] = ["ws", "http/pull", "http/log"];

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
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn build_sync_admission(revocations: Arc<Mutex<RevocationRegistry>>) -> SyncAdmission {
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

fn build_chain_event(seed: u8) -> Result<Event, TestCaseError> {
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
        .map_err(|err| TestCaseError::fail(format!("chain::sign failed: {err}")))
}

fn make_envelope(
    domain: &str,
    tenant: &str,
    peer_key: [u8; 32],
    payload: &[u8],
) -> Result<Envelope, TestCaseError> {
    let payload_id = PayloadId::of(HashProfile::RawBlake3_256, payload)
        .map_err(|err| TestCaseError::fail(format!("PayloadId::of failed: {err}")))?;
    let payload_length = u64::try_from(payload.len())
        .map_err(|err| TestCaseError::fail(format!("payload_length overflow: {err}")))?;
    Ok(Envelope {
        body: Body {
            domain: domain.to_owned(),
            context: tenant.to_owned(),
            subject: None,
            graph: None,
            predecessor: None,
            signer_id: hex_encode(&peer_key),
            key: peer_key,
            suite: SUITE_ED25519.to_owned(),
            payload_id,
            payload_length,
        },
        payload: payload.to_vec(),
        signature: [0_u8; 64],
    })
}

fn make_context(principal: &str, tenant: &str) -> Result<AdmissionContext, TestCaseError> {
    AdmissionContext::new(principal, tenant, "admission:write")
        .map_err(|err| TestCaseError::fail(format!("AdmissionContext::new failed: {err:?}")))
}

fn make_op_id(tag: &str) -> Result<OperationId, TestCaseError> {
    OperationId::new(tag.to_owned())
        .map_err(|err| TestCaseError::fail(format!("OperationId::new failed: {err:?}")))
}

fn open_temp_store() -> Result<(tempfile::TempDir, EventStore), TestCaseError> {
    let dir = tempfile::tempdir()
        .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
    let store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
        .map_err(|err| TestCaseError::fail(format!("EventStore::open failed: {err}")))?;
    Ok((dir, store))
}

proptest! {
    #[test]
    fn sync_admission_refuses_foreign_domains_at_carrier_gate(
        domain in "[a-z0-9/_-]{1,32}".prop_filter(
            "must not equal SYNC_DOMAIN",
            |d| d != SYNC_DOMAIN,
        ),
        author_seed in 1_u8..=250_u8,
        now_ms in 0_u64..100_000_u64,
    ) {
        let (_dir, mut store) = open_temp_store()?;
        let event = build_chain_event(author_seed)?;
        let peer_key = *SigningKey::from_bytes(&[author_seed; 32]).verifying_key().as_bytes();
        let envelope = make_envelope(&domain, "tenant-r168", peer_key, &event.bytes)?;
        let context = make_context(&hex_encode(&peer_key), "tenant-r168")?;
        let op_id = make_op_id("op-r168-foreign-domain")?;
        let admission = build_sync_admission(Arc::new(Mutex::new(RevocationRegistry::new())));

        let res = admission.admit(&mut store, op_id, &envelope, &context, now_ms);
        match res {
            Err(err @ LifecycleRejection::Gate(AdmissionRejection::Malformed(_))) => {
                prop_assert_eq!(err.stage(), "gate");
                prop_assert_eq!(err.class(), "malformed");
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Gate(Malformed) for foreign domain {domain:?}, got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn sync_admission_refuses_non_chain_payloads_at_carrier_gate(
        garbage in prop::collection::vec(any::<u8>(), 0..96),
        peer_seed in 1_u8..=250_u8,
        now_ms in 0_u64..100_000_u64,
    ) {
        let (_dir, mut store) = open_temp_store()?;
        let peer_key = *SigningKey::from_bytes(&[peer_seed; 32]).verifying_key().as_bytes();
        let envelope = make_envelope(SYNC_DOMAIN, "tenant-r168", peer_key, &garbage)?;
        let context = make_context(&hex_encode(&peer_key), "tenant-r168")?;
        let op_id = make_op_id("op-r168-bad-payload")?;
        let admission = build_sync_admission(Arc::new(Mutex::new(RevocationRegistry::new())));

        let res = admission.admit(&mut store, op_id, &envelope, &context, now_ms);
        match res {
            Err(err @ LifecycleRejection::Gate(AdmissionRejection::Malformed(_))) => {
                prop_assert_eq!(err.stage(), "gate");
                prop_assert_eq!(err.class(), "malformed");
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Gate(Malformed) for invalid chain payload, got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn sync_admission_refuses_relayed_event_from_revoked_author(
        author_seed in 1_u8..=120_u8,
        peer_offset in 1_u8..=120_u8,
        effective_from in 0_u64..50_000_u64,
        delta in 0_u64..50_000_u64,
    ) {
        let peer_seed = author_seed.wrapping_add(peer_offset).max(1);
        prop_assume!(peer_seed != author_seed);
        let now_ms = effective_from.saturating_add(delta);

        let (_dir, mut store) = open_temp_store()?;
        let event = build_chain_event(author_seed)?;
        let author_key = *event.header.verifying_key.as_bytes();
        let peer_key = *SigningKey::from_bytes(&[peer_seed; 32]).verifying_key().as_bytes();

        let mut registry = RevocationRegistry::new();
        registry
            .apply_revocation(RevocationRecord {
                record_id: "rev-author-r168".to_owned(),
                subject: RevocationSubject::Key(author_key),
                effective_from,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: effective_from,
            })
            .map_err(|err| TestCaseError::fail(format!("apply_revocation failed: {err:?}")))?;

        let admission = build_sync_admission(Arc::new(Mutex::new(registry)));
        let envelope = make_envelope(SYNC_DOMAIN, "tenant-r168", peer_key, &event.bytes)?;
        let context = make_context(&hex_encode(&peer_key), "tenant-r168")?;
        let op_id = make_op_id("op-r168-revoked-author")?;

        let res = admission.admit(&mut store, op_id, &envelope, &context, now_ms);
        match res {
            Err(err @ LifecycleRejection::Gate(AdmissionRejection::Policy { .. })) => {
                prop_assert_eq!(err.stage(), "gate");
                prop_assert_eq!(err.class(), "policy");
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Gate(Policy) for revoked author, got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn sync_admission_refuses_revoked_relaying_peer_key(
        author_seed in 1_u8..=120_u8,
        peer_offset in 1_u8..=120_u8,
        effective_from in 0_u64..50_000_u64,
        delta in 0_u64..50_000_u64,
    ) {
        let peer_seed = author_seed.wrapping_add(peer_offset).max(1);
        let now_ms = effective_from.saturating_add(delta);

        let (_dir, mut store) = open_temp_store()?;
        let event = build_chain_event(author_seed)?;
        let peer_key = *SigningKey::from_bytes(&[peer_seed; 32]).verifying_key().as_bytes();

        let mut registry = RevocationRegistry::new();
        registry
            .apply_revocation(RevocationRecord {
                record_id: "rev-peer-key-r168".to_owned(),
                subject: RevocationSubject::Key(peer_key),
                effective_from,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: effective_from,
            })
            .map_err(|err| TestCaseError::fail(format!("apply_revocation failed: {err:?}")))?;

        let admission = build_sync_admission(Arc::new(Mutex::new(registry)));
        let envelope = make_envelope(SYNC_DOMAIN, "tenant-r168", peer_key, &event.bytes)?;
        let context = make_context(&hex_encode(&peer_key), "tenant-r168")?;
        let op_id = make_op_id("op-r168-revoked-peer-key")?;

        let res = admission.admit(&mut store, op_id, &envelope, &context, now_ms);
        match res {
            Err(err @ LifecycleRejection::Gate(AdmissionRejection::Policy { .. })) => {
                prop_assert_eq!(err.stage(), "gate");
                prop_assert_eq!(err.class(), "policy");
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Gate(Policy) for revoked peer key, got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn sync_admission_refuses_disabled_presenting_peer(
        principal in "[a-z0-9._-]{3,24}",
        author_seed in 1_u8..=200_u8,
        effective_from in 0_u64..50_000_u64,
        delta in 0_u64..50_000_u64,
    ) {
        let now_ms = effective_from.saturating_add(delta);
        let (_dir, mut store) = open_temp_store()?;
        let event = build_chain_event(author_seed)?;
        let peer_key = *SigningKey::from_bytes(&[author_seed; 32]).verifying_key().as_bytes();

        let mut registry = RevocationRegistry::new();
        registry
            .apply_revocation(RevocationRecord {
                record_id: "rev-peer-r168".to_owned(),
                subject: RevocationSubject::Peer(principal.clone()),
                effective_from,
                effective_until: None,
                reason: RevocationReason::PeerCompromise,
                recorded_at: effective_from,
            })
            .map_err(|err| TestCaseError::fail(format!("apply_revocation failed: {err:?}")))?;

        let admission = build_sync_admission(Arc::new(Mutex::new(registry)));
        let envelope = make_envelope(SYNC_DOMAIN, "tenant-r168", peer_key, &event.bytes)?;
        let context = make_context(&principal, "tenant-r168")?;
        let op_id = make_op_id("op-r168-disabled-peer")?;

        let res = admission.admit(&mut store, op_id, &envelope, &context, now_ms);
        match res {
            Err(err @ LifecycleRejection::Gate(AdmissionRejection::Policy { .. })) => {
                prop_assert_eq!(err.stage(), "gate");
                prop_assert_eq!(err.class(), "policy");
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Gate(Policy) for disabled peer {principal:?}, got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn bridge_batch_admission_preserves_binding_and_strict_topic_allowlist(
        binding_id in "[a-zA-Z0-9:._/-]{1,40}",
        disallowed in "[a-zA-Z0-9/_-]{0,28}".prop_filter(
            "must not be an allowed Bridge topic",
            |t| !ALLOWED_BRIDGE_TOPICS.contains(&t.as_str()),
        ),
    ) {
        let rev_mem = Arc::new(Mutex::new(RevocationRegistry::new()));
        let mem = BridgeBatchAdmission::memory(binding_id.clone(), rev_mem);
        prop_assert_eq!(mem.binding_id(), binding_id.as_str());
        for topic in ALLOWED_BRIDGE_TOPICS {
            prop_assert!(mem.allows_topic(topic));
        }
        prop_assert!(!mem.allows_topic(&disallowed));
        let dbg_mem = format!("{mem:?}");
        prop_assert!(dbg_mem.contains("BridgeBatchAdmission"));
        prop_assert!(dbg_mem.contains(&binding_id));

        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let rev_dur = Arc::new(Mutex::new(RevocationRegistry::new()));
        let dur = BridgeBatchAdmission::durable(dir.path(), binding_id.clone(), rev_dur);
        prop_assert_eq!(dur.binding_id(), binding_id.as_str());
        for topic in ALLOWED_BRIDGE_TOPICS {
            prop_assert!(dur.allows_topic(topic));
        }
        prop_assert!(!dur.allows_topic(&disallowed));
    }

    #[test]
    fn sync_admission_durable_enforces_carrier_gate_and_formats_debug(
        domain in "[a-z0-9/_-]{1,24}".prop_filter(
            "must not equal SYNC_DOMAIN",
            |d| d != SYNC_DOMAIN,
        ),
        seed in 1_u8..=200_u8,
    ) {
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let gate = AdmissionGate::new(
            GatePolicy::admitting([SYNC_DOMAIN.to_owned()]),
            StaticSignerDirectory::new(),
            ScopeBindingAuthorizer,
        );
        let admission = SyncAdmission::durable(
            dir.path(),
            gate,
            Arc::new(AllowAllReauthorizer),
            Arc::new(Mutex::new(RevocationRegistry::new())),
        );
        let dbg_admission = format!("{admission:?}");
        prop_assert!(dbg_admission.contains("SyncAdmission"));

        let (_store_dir, mut store) = open_temp_store()?;
        let event = build_chain_event(seed)?;
        let peer_key = *SigningKey::from_bytes(&[seed; 32]).verifying_key().as_bytes();
        let envelope = make_envelope(&domain, "tenant-r168", peer_key, &event.bytes)?;
        let context = make_context(&hex_encode(&peer_key), "tenant-r168")?;
        let op_id = make_op_id("op-r168-durable-foreign")?;

        let res = admission.admit(&mut store, op_id, &envelope, &context, 100);
        prop_assert!(matches!(
            res,
            Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(_)))
        ));
    }
}

#[test]
fn admission_domain_constants_are_distinct() {
    assert_eq!(SYNC_DOMAIN, "id/sync");
    assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");
    assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);
}
