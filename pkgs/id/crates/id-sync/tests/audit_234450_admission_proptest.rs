//! Property-based tests auditing `id_sync::admission` (`SyncAdmission` carrier
//! decode-before-revocation ordering, B02 envelope/peer/relayed-author
//! revocation denials across memory and durable adapters, and
//! `BridgeBatchAdmission` binding/topic allowlist invariants).
//!
//! Producer telemetry:
//! - Executing model: `Gemini` (generic runtime name)
//! - Timestamp: `2026-12-31T23:44:50Z` UTC / `2026-12-31T17:44:50-06:00` (`America/Chicago`)
//! - Seed: `c818af9057a93db7` (Rank `#26`)
//! - Refs: `#10192`, `#17198`, `#17179`, `#4406`

#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::fmt::Write as _;
use std::sync::{Arc, Mutex};

use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, EnvelopeError, PayloadId, SUITE_ED25519};
use id_core::waiting::WaitingLimits;
use id_events::event_store::EventStore;
use id_store::admission::{
    AdmissionPipeline, LifecycleRejection, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    Reauthorizer,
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

#[derive(Debug)]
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

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn sync_gate() -> AdmissionGate {
    AdmissionGate::new(
        GatePolicy::admitting([SYNC_DOMAIN.to_owned()]),
        StaticSignerDirectory::new(),
        ScopeBindingAuthorizer,
    )
}

fn memory_sync_admission(revocations: Arc<Mutex<RevocationRegistry>>) -> SyncAdmission {
    let pipeline = AdmissionPipeline::new(
        sync_gate(),
        Arc::new(AllowReauthorizer),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    SyncAdmission::new(pipeline, revocations)
}

fn build_envelope(
    domain: &str,
    tenant: &str,
    peer_key: [u8; 32],
    payload: &[u8],
) -> Result<Envelope, TestCaseError> {
    let payload_id = PayloadId::of(HashProfile::RawBlake3_256, payload)
        .map_err(|err| TestCaseError::fail(format!("PayloadId::of failed: {err}")))?;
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
            payload_length: u64::try_from(payload.len()).unwrap_or(u64::MAX),
        },
        payload: payload.to_vec(),
        signature: [0u8; 64],
    })
}

fn minimal_ext() -> ChainExt {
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
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn carrier_domain_and_malformed_payload_gate_reject_before_revocation(
        wrong_domain in "[a-z0-9/_-]{1,24}".prop_filter("must differ from SYNC_DOMAIN", |d| d != SYNC_DOMAIN),
        tenant in "[a-z0-9_-]{1,16}",
        peer_seed in any::<[u8; 32]>(),
        op_bytes in any::<[u8; 32]>(),
        garbage in prop::collection::vec(any::<u8>(), 0..48),
        now_ms in 1_000u64..=5_000_000,
    ) {
        let peer = SigningKey::from_bytes(&peer_seed);
        let peer_pub = *peer.verifying_key().as_bytes();

        // Pre-revoke the envelope key to prove lock-free carrier decode runs
        // before B02 revocation checks.
        let mut reg = RevocationRegistry::new();
        reg.apply_revocation(RevocationRecord {
            record_id: "pre-revoked-peer".to_owned(),
            subject: RevocationSubject::Key(peer_pub),
            effective_from: 0,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: 0,
        })
        .map_err(|err| TestCaseError::fail(format!("apply_revocation failed: {err:?}")))?;
        let admission = memory_sync_admission(Arc::new(Mutex::new(reg)));

        let dir = tempfile::tempdir().map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let ctx = AdmissionContext::new(hex_encode(&peer_pub), &tenant, "admission:write")
            .map_err(|err| TestCaseError::fail(format!("{err:?}")))?;

        let op_dom = OperationId::new(hex_encode(&op_bytes))
            .map_err(|err| TestCaseError::fail(format!("{err:?}")))?;
        let wrong_dom_env = build_envelope(&wrong_domain, &tenant, peer_pub, &garbage)?;
        let dom_res = admission.admit(&mut store, op_dom, &wrong_dom_env, &ctx, now_ms);
        // Bind first: `prop_assert!` stringifies its condition into a format
        // string, so struct-pattern braces inside it do not parse.
        let dom_is_domain_field = matches!(
            dom_res,
            Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(
                EnvelopeError::Field { field: "domain", .. }
            )))
        );
        prop_assert!(dom_is_domain_field);

        let op_pay = OperationId::new(hex_encode(&op_bytes))
            .map_err(|err| TestCaseError::fail(format!("{err:?}")))?;
        let bad_payload_env = build_envelope(SYNC_DOMAIN, &tenant, peer_pub, &garbage)?;
        let pay_res = admission.admit(&mut store, op_pay, &bad_payload_env, &ctx, now_ms);
        let pay_is_payload_field = matches!(
            pay_res,
            Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(
                EnvelopeError::Field { field: "payload", .. }
            )))
        );
        prop_assert!(pay_is_payload_field);
    }

    #[test]
    fn revocation_gate_blocks_envelope_key_disabled_peer_and_relayed_author(
        peer_seed in any::<[u8; 32]>(),
        author_seed in any::<[u8; 32]>(),
        tenant in "[a-z0-9_-]{1,16}",
        op_bytes in any::<[u8; 32]>(),
        now_ms in 1_000u64..=5_000_000,
    ) {
        prop_assume!(peer_seed != author_seed);

        let peer = SigningKey::from_bytes(&peer_seed);
        let peer_pub = *peer.verifying_key().as_bytes();
        let principal = hex_encode(&peer_pub);

        let author = SigningKey::from_bytes(&author_seed);
        let author_pub = *author.verifying_key().as_bytes();
        let event = sign(&author, 0, None, None, minimal_ext())
            .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;
        let env = build_envelope(SYNC_DOMAIN, &tenant, peer_pub, &event.bytes)?;

        let dir = tempfile::tempdir().map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let ctx = AdmissionContext::new(&principal, &tenant, "admission:write")
            .map_err(|err| TestCaseError::fail(format!("{err:?}")))?;

        // Branch 1: Revoked envelope key.
        let mut reg_key = RevocationRegistry::new();
        reg_key
            .apply_revocation(RevocationRecord {
                record_id: "rev-env-key".to_owned(),
                subject: RevocationSubject::Key(peer_pub),
                effective_from: 0,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: 0,
            })
            .map_err(|err| TestCaseError::fail(format!("{err:?}")))?;
        let adm_key = memory_sync_admission(Arc::new(Mutex::new(reg_key)));
        let op1 = OperationId::new(hex_encode(&op_bytes))
            .map_err(|err| TestCaseError::fail(format!("{err:?}")))?;
        match adm_key.admit(&mut store, op1, &env, &ctx, now_ms) {
            Err(LifecycleRejection::Gate(AdmissionRejection::Policy { problem })) => {
                prop_assert!(problem.contains("envelope key"));
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Policy(envelope key), got {other:?}"
                )));
            }
        }

        // Branch 2: Disabled presenting peer.
        let mut reg_peer = RevocationRegistry::new();
        reg_peer
            .apply_revocation(RevocationRecord {
                record_id: "rev-peer".to_owned(),
                subject: RevocationSubject::Peer(principal),
                effective_from: 0,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: 0,
            })
            .map_err(|err| TestCaseError::fail(format!("{err:?}")))?;
        let adm_peer = memory_sync_admission(Arc::new(Mutex::new(reg_peer)));
        let op2 = OperationId::new(hex_encode(&op_bytes))
            .map_err(|err| TestCaseError::fail(format!("{err:?}")))?;
        match adm_peer.admit(&mut store, op2, &env, &ctx, now_ms) {
            Err(LifecycleRejection::Gate(AdmissionRejection::Policy { problem })) => {
                prop_assert!(problem.contains("presenting peer"));
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Policy(presenting peer), got {other:?}"
                )));
            }
        }

        // Branch 3: Distinct relayed author key revoked on durable adapter.
        let mut reg_author = RevocationRegistry::new();
        reg_author
            .apply_revocation(RevocationRecord {
                record_id: "rev-author".to_owned(),
                subject: RevocationSubject::Key(author_pub),
                effective_from: 0,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: 0,
            })
            .map_err(|err| TestCaseError::fail(format!("{err:?}")))?;
        let durable_dir = tempfile::tempdir().map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let adm_author = SyncAdmission::durable(
            durable_dir.path(),
            sync_gate(),
            Arc::new(AllowReauthorizer),
            Arc::new(Mutex::new(reg_author)),
        );
        let op3 = OperationId::new(hex_encode(&op_bytes))
            .map_err(|err| TestCaseError::fail(format!("{err:?}")))?;
        match adm_author.admit(&mut store, op3, &env, &ctx, now_ms) {
            Err(LifecycleRejection::Gate(AdmissionRejection::Policy { problem })) => {
                prop_assert!(problem.contains("event author"));
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Policy(event author), got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn bridge_batch_admission_topic_allowlist_and_binding_invariants(
        binding_id in "[a-z0-9_-]{1,24}",
        topic in "[a-zA-Z0-9/_-]{0,20}",
    ) {
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let mem = BridgeBatchAdmission::memory(binding_id.clone(), Arc::clone(&revocations));
        let dir = tempfile::tempdir().map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let dur = BridgeBatchAdmission::durable(dir.path(), binding_id.clone(), revocations);

        let expected_allowed = matches!(topic.as_str(), "ws" | "http/pull" | "http/log");
        prop_assert_eq!(mem.binding_id(), binding_id.as_str());
        prop_assert_eq!(dur.binding_id(), binding_id.as_str());
        prop_assert_eq!(mem.allows_topic(&topic), expected_allowed);
        prop_assert_eq!(dur.allows_topic(&topic), expected_allowed);

        let mem_dbg = format!("{mem:?}");
        let dur_dbg = format!("{dur:?}");
        prop_assert!(mem_dbg.contains("BridgeBatchAdmission"));
        prop_assert!(mem_dbg.contains(&binding_id));
        prop_assert!(dur_dbg.contains("BridgeBatchAdmission"));
        prop_assert!(dur_dbg.contains(&binding_id));
    }
}

#[test]
fn admission_domain_constants_and_bridge_topic_boundaries() {
    assert_eq!(SYNC_DOMAIN, "id/sync");
    assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");
    assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);

    let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
    let bridge = BridgeBatchAdmission::memory("binding-boundary", revocations);
    assert!(bridge.allows_topic("ws"));
    assert!(bridge.allows_topic("http/pull"));
    assert!(bridge.allows_topic("http/log"));
    assert!(!bridge.allows_topic(""));
    assert!(!bridge.allows_topic("WS"));
    assert!(!bridge.allows_topic("wss"));
    assert!(!bridge.allows_topic("http/push"));
}
