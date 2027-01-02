//! Property-based audit suite for `id_sync::admission`
//! (Run 227, `gemini-id-sync-audit-r227`, Refs #10192).
//!
//! Covers:
//! - Domain constant separation (`SYNC_DOMAIN` vs `BRIDGE_ADMISSION_DOMAIN`) and
//!   `BridgeBatchAdmission::memory` binding preservation + canonical receive-leg
//!   topic allowlisting (`"ws"`, `"http/pull"`, `"http/log"`).
//! - `SyncAdmission::admit` fail-closed rejection of wrong-domain envelopes and
//!   malformed non-chain payloads across arbitrary inputs.
//! - B02 `RevocationRegistry` enforcement on both event-author keys and sending
//!   peer keys during `SyncAdmission::admit`.

#![forbid(unsafe_code)]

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

fn make_envelope(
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
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `BridgeBatchAdmission::memory` preserves `binding_id()`, permits only the
    /// three canonical Bridge receive legs, and `SYNC_DOMAIN != BRIDGE_ADMISSION_DOMAIN`.
    #[test]
    fn bridge_batch_admission_binding_topics_and_domain_separation(
        binding_id in "[a-zA-Z0-9._-]{1,32}",
        other_topic in "[a-z0-9/_-]{1,24}",
    ) {
        prop_assume!(other_topic != "ws" && other_topic != "http/pull" && other_topic != "http/log");
        prop_assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);
        prop_assert!(!SYNC_DOMAIN.is_empty());
        prop_assert!(!BRIDGE_ADMISSION_DOMAIN.is_empty());

        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let bridge = BridgeBatchAdmission::memory(binding_id.clone(), revocations);
        prop_assert_eq!(bridge.binding_id(), binding_id.as_str());
        prop_assert!(bridge.allows_topic("ws"));
        prop_assert!(bridge.allows_topic("http/pull"));
        prop_assert!(bridge.allows_topic("http/log"));
        prop_assert!(!bridge.allows_topic(&other_topic));
    }

    /// `SyncAdmission::admit` rejects wrong-domain envelopes and malformed non-chain
    /// payloads fail-closed across arbitrary peers, domains, and payload bytes.
    #[test]
    fn sync_admission_rejects_wrong_domain_and_malformed_payload(
        peer_seed in any::<[u8; 32]>(),
        wrong_domain in "[a-z0-9/_-]{1,24}",
        garbage in prop::collection::vec(any::<u8>(), 0..=64),
        op_id_bytes in any::<[u8; 32]>(),
        now_ms in 1_000_u64..=100_000_u64,
    ) {
        prop_assume!(wrong_domain != SYNC_DOMAIN);
        let peer = SigningKey::from_bytes(&peer_seed);
        let peer_pub = *peer.verifying_key().as_bytes();
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let admission = build_sync_admission(revocations);

        let dir = tempfile::tempdir().map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let ctx = AdmissionContext::new(hex_encode(&peer_pub), "tenant-r227", "admission:write")
            .map_err(|err| TestCaseError::fail(format!("AdmissionContext::new failed: {err}")))?;

        let op_id = OperationId::new(hex_encode(&op_id_bytes))
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let wrong_dom_env = make_envelope(&wrong_domain, "tenant-r227", peer_pub, &garbage)?;
        prop_assert!(admission.admit(&mut store, op_id.clone(), &wrong_dom_env, &ctx, now_ms).is_err());

        let bad_payload_env = make_envelope(SYNC_DOMAIN, "tenant-r227", peer_pub, &garbage)?;
        prop_assert!(admission.admit(&mut store, op_id, &bad_payload_env, &ctx, now_ms).is_err());
    }

    /// Revoking either the event author's key or the sending peer's key in the B02
    /// `RevocationRegistry` causes `SyncAdmission::admit` to reject the inbound event.
    #[test]
    fn sync_admission_rejects_revoked_author_or_revoked_sender(
        author_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        op_id_bytes in any::<[u8; 32]>(),
        revoke_author in any::<bool>(),
        now_ms in 1_000_u64..=100_000_u64,
    ) {
        let author = SigningKey::from_bytes(&author_seed);
        let author_pub = *author.verifying_key().as_bytes();
        let peer = SigningKey::from_bytes(&peer_seed);
        let peer_pub = *peer.verifying_key().as_bytes();

        let event = sign(&author, 0, None, None, sample_chain_ext())
            .map_err(|err| TestCaseError::fail(format!("chain::sign failed: {err}")))?;
        let payload = event.bytes;

        let revoked_key = if revoke_author { author_pub } else { peer_pub };
        let mut registry = RevocationRegistry::new();
        let rev_res = registry.apply_revocation(RevocationRecord {
            record_id: "rev-r227".to_owned(),
            subject: RevocationSubject::Key(revoked_key),
            effective_from: 0,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: 0,
        });
        prop_assert!(rev_res.is_ok());

        let admission = build_sync_admission(Arc::new(Mutex::new(registry)));
        let dir = tempfile::tempdir().map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let ctx = AdmissionContext::new(hex_encode(&peer_pub), "tenant-r227", "admission:write")
            .map_err(|err| TestCaseError::fail(format!("AdmissionContext::new failed: {err}")))?;
        let op_id = OperationId::new(hex_encode(&op_id_bytes))
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let env = make_envelope(SYNC_DOMAIN, "tenant-r227", peer_pub, &payload)?;

        prop_assert!(admission.admit(&mut store, op_id, &env, &ctx, now_ms).is_err());
    }
}
