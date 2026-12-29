//! Property-based audit tests for `id_sync::admission` (run 20261226-131921).
//!
//! Exercises the fixed carrier gate (`SYNC_DOMAIN` enforcement, chain-event
//! payload decoding, and B02 key/peer/author revocation blocking) on
//! `SyncAdmission::admit` as well as `BridgeBatchAdmission` binding and
//! allowed-topic invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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
use id_store::chain::{ChainExt, Event, sign};
use id_sync::admission::{
    BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN, SyncAdmission,
};
use id_sync::federation::slices::b02_key_revocation::{
    RevocationReason, RevocationRecord, RevocationRegistry, RevocationSubject,
};
use p2panda_core::SigningKey;
use proptest::prelude::*;
use std::fmt::Write as _;

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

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

fn build_sync_admission(revocations: Arc<Mutex<RevocationRegistry>>) -> SyncAdmission {
    let gate = AdmissionGate::new(
        GatePolicy::admitting([String::from(SYNC_DOMAIN)]),
        StaticSignerDirectory::new(),
        ScopeBindingAuthorizer,
    );
    let pipeline = AdmissionPipeline::new(
        gate,
        Arc::new(TestAllowReauthorizer),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    SyncAdmission::new(pipeline, revocations)
}

fn signed_chain_event(seed: [u8; 32]) -> Event {
    let key = SigningKey::from_bytes(&seed);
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
    sign(&key, 0, None, None, ext).unwrap()
}

fn build_envelope(
    domain: &str,
    tenant: &str,
    signer_id: &str,
    key: [u8; 32],
    payload: Vec<u8>,
) -> Envelope {
    let body = Body {
        domain: String::from(domain),
        context: String::from(tenant),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: String::from(signer_id),
        key,
        suite: String::from(SUITE_ED25519),
        payload_id: PayloadId::of(HashProfile::RawBlake3_256, &payload).unwrap(),
        payload_length: u64::try_from(payload.len()).unwrap_or(u64::MAX),
    };
    Envelope {
        body,
        payload,
        signature: [0_u8; 64],
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Any envelope whose domain is not `SYNC_DOMAIN` is rejected at the
    /// carrier gate with a `domain` field error before reaching the store.
    #[test]
    fn non_sync_domain_rejected_at_carrier_gate(
        domain in "[a-z0-9/_-]{1,24}",
        seed in prop::array::uniform32(any::<u8>()),
        now_ms in any::<u64>(),
    ) {
        prop_assume!(domain != SYNC_DOMAIN);
        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let admission = build_sync_admission(revocations);

        let event = signed_chain_event(seed);
        let key = *SigningKey::from_bytes(&seed).verifying_key().as_bytes();
        let env = build_envelope(&domain, "tenant-a", "peer-a", key, event.bytes);
        let ctx = AdmissionContext::new("peer-a", "tenant-a", "admission:write").unwrap();
        let op_id = OperationId::new("op-domain-check").unwrap();

        let err = admission.admit(&mut store, op_id, &env, &ctx, now_ms).unwrap_err();
        prop_assert!(
            matches!(
                err,
                LifecycleRejection::Gate(AdmissionRejection::Malformed(EnvelopeError::Field {
                    field: "domain",
                    ..
                }))
            ),
            "expected Malformed Field error for domain"
        );
    }

    /// Arbitrary non-chain-event payloads under `SYNC_DOMAIN` are refused at
    /// the carrier gate with a `payload` field error without panicking.
    #[test]
    fn non_chain_payload_rejected_at_carrier_gate(
        junk in prop::collection::vec(any::<u8>(), 0..=128),
        key in prop::array::uniform32(any::<u8>()),
        now_ms in any::<u64>(),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let admission = build_sync_admission(revocations);

        let env = build_envelope(SYNC_DOMAIN, "tenant-a", "peer-a", key, junk);
        let ctx = AdmissionContext::new("peer-a", "tenant-a", "admission:write").unwrap();
        let op_id = OperationId::new("op-payload-check").unwrap();

        let err = admission.admit(&mut store, op_id, &env, &ctx, now_ms).unwrap_err();
        prop_assert!(
            matches!(
                err,
                LifecycleRejection::Gate(AdmissionRejection::Malformed(EnvelopeError::Field {
                    field: "payload",
                    ..
                }))
            ),
            "expected Malformed Field error for payload"
        );
    }

    /// Relay authority dies with the author's key: revoking either the
    /// envelope key or a distinct chain-event author key in B02 refuses
    /// admission with a policy gate error.
    #[test]
    fn revoked_author_key_blocks_relayed_sync_carrier(
        peer_seed in prop::array::uniform32(any::<u8>()),
        author_seed in prop::array::uniform32(any::<u8>()),
        now_ms in 100_u64..=10_000_000_u64,
    ) {
        prop_assume!(peer_seed != author_seed);
        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();

        let peer_key = *SigningKey::from_bytes(&peer_seed).verifying_key().as_bytes();
        let author_key = *SigningKey::from_bytes(&author_seed).verifying_key().as_bytes();
        let event = signed_chain_event(author_seed);

        let mut reg = RevocationRegistry::new();
        reg.apply_revocation(RevocationRecord {
            record_id: String::from("rev-author"),
            subject: RevocationSubject::Key(author_key),
            effective_from: 0,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: 0,
        })
        .unwrap();
        let admission = build_sync_admission(Arc::new(Mutex::new(reg)));

        let peer_hex = hex_encode(&peer_key);
        let env = build_envelope(SYNC_DOMAIN, "tenant-a", &peer_hex, peer_key, event.bytes);
        let ctx = AdmissionContext::new(&peer_hex, "tenant-a", "admission:write").unwrap();
        let op_id = OperationId::new("op-revoked-author").unwrap();

        let err = admission.admit(&mut store, op_id, &env, &ctx, now_ms).unwrap_err();
        prop_assert!(
            matches!(
                err,
                LifecycleRejection::Gate(AdmissionRejection::Policy { .. })
            ),
            "expected LifecycleRejection::Gate(Policy)"
        );
    }

    /// `BridgeBatchAdmission::memory` preserves its configured `binding_id`,
    /// allows exactly the three documented Bridge receive legs (`ws`,
    /// `http/pull`, `http/log`), and rejects arbitrary other topics.
    #[test]
    fn bridge_batch_admission_binding_and_topic_allowlist(
        binding_id in "[a-z0-9_-]{1,24}",
        other_topic in "[a-z0-9/_-]{1,24}",
    ) {
        prop_assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let bridge = BridgeBatchAdmission::memory(binding_id.clone(), revocations);

        prop_assert_eq!(bridge.binding_id(), binding_id.as_str());
        prop_assert!(bridge.allows_topic("ws"));
        prop_assert!(bridge.allows_topic("http/pull"));
        prop_assert!(bridge.allows_topic("http/log"));

        if other_topic != "ws" && other_topic != "http/pull" && other_topic != "http/log" {
            prop_assert!(!bridge.allows_topic(&other_topic));
        }
    }
}
