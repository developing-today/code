//! Property-based tests for `id_sync::admission`.
//!
//! Covers `SyncAdmission` carrier-gate domain refusal, malformed-payload
//! refusal, B02 peer-key and author-key revocation enforcement,
//! `BridgeBatchAdmission::memory` binding preservation and canonical receive-leg
//! topic allowlisting, and domain constant / `Debug` invariants.
//!
//! Refs #10192, #17179, #17198.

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
        use std::fmt::Write as _;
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
            payload_length: payload.len() as u64,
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
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Envelopes whose domain is not `SYNC_DOMAIN` or whose payload is not a
    /// valid chain event are rejected cleanly by `SyncAdmission::admit`.
    #[test]
    fn prop_sync_admission_rejects_wrong_domain_and_malformed_payload(
        domain in "[a-z0-9/_-]{1,24}".prop_filter("must not be SYNC_DOMAIN", |d| d != SYNC_DOMAIN),
        tenant in "[a-z0-9_-]{1,16}",
        peer_seed in any::<[u8; 32]>(),
        op_id_bytes in any::<[u8; 32]>(),
        garbage in proptest::collection::vec(any::<u8>(), 0..64),
        now_ms in 1_000u64..=10_000_000,
    ) {
        let peer = SigningKey::from_bytes(&peer_seed);
        let peer_pub = *peer.verifying_key().as_bytes();
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let admission = build_sync_admission(revocations);
        let dir = tempfile::tempdir().map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let Ok(ctx) = AdmissionContext::new(hex_encode(&peer_pub), &tenant, "admission:write") else {
            prop_assert!(false, "AdmissionContext::new failed");
            return Ok(());
        };

        let wrong_dom_env = make_envelope(&domain, &tenant, peer_pub, &garbage)?;
        let op1 = OperationId::new(hex_encode(&op_id_bytes))
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        prop_assert!(admission.admit(&mut store, op1, &wrong_dom_env, &ctx, now_ms).is_err());

        let bad_payload_env = make_envelope(SYNC_DOMAIN, &tenant, peer_pub, &garbage)?;
        let op2 = OperationId::new(hex_encode(&op_id_bytes))
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        prop_assert!(admission.admit(&mut store, op2, &bad_payload_env, &ctx, now_ms).is_err());
    }

    /// Valid signed chain events are refused by `SyncAdmission::admit` whenever
    /// either the peer key or the event author key is revoked in B02.
    #[test]
    fn prop_sync_admission_rejects_revoked_peer_and_revoked_author(
        author_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        op_id_bytes in any::<[u8; 32]>(),
        revoke_peer in any::<bool>(),
        now_ms in 1_000u64..=10_000_000,
    ) {
        let author = SigningKey::from_bytes(&author_seed);
        let author_pub = *author.verifying_key().as_bytes();
        let peer = SigningKey::from_bytes(&peer_seed);
        let peer_pub = *peer.verifying_key().as_bytes();

        let Ok(event) = sign(&author, 0, None, None, minimal_ext()) else {
            prop_assert!(false, "chain::sign failed");
            return Ok(());
        };

        let revoked_key = if revoke_peer { peer_pub } else { author_pub };
        let mut registry = RevocationRegistry::new();
        let rev_res = registry.apply_revocation(RevocationRecord {
            record_id: "rev-131605".to_owned(),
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
        let Ok(ctx) = AdmissionContext::new(hex_encode(&peer_pub), "tenant-a", "admission:write") else {
            prop_assert!(false, "AdmissionContext::new failed");
            return Ok(());
        };

        let env = make_envelope(SYNC_DOMAIN, "tenant-a", peer_pub, &event.bytes)?;
        let op = OperationId::new(hex_encode(&op_id_bytes))
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        prop_assert!(admission.admit(&mut store, op, &env, &ctx, now_ms).is_err());
    }

    /// `BridgeBatchAdmission::memory` preserves `binding_id`, permits only the
    /// three canonical Bridge receive legs (`ws`, `http/pull`, `http/log`),
    /// formats `Debug` cleanly, and keeps `SYNC_DOMAIN != BRIDGE_ADMISSION_DOMAIN`.
    #[test]
    fn prop_bridge_batch_admission_binding_topic_and_debug_invariants(
        binding_id in "[a-zA-Z0-9:._-]{1,40}",
        other_topic in "[a-z0-9/_-]{1,32}",
    ) {
        prop_assume!(other_topic != "ws" && other_topic != "http/pull" && other_topic != "http/log");
        prop_assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);

        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let bridge = BridgeBatchAdmission::memory(binding_id.clone(), Arc::clone(&revocations));
        prop_assert_eq!(bridge.binding_id(), binding_id.as_str());
        prop_assert!(bridge.allows_topic("ws"));
        prop_assert!(bridge.allows_topic("http/pull"));
        prop_assert!(bridge.allows_topic("http/log"));
        prop_assert!(!bridge.allows_topic(&other_topic));

        let dbg_bridge = format!("{bridge:?}");
        prop_assert!(dbg_bridge.contains("BridgeBatchAdmission"));
        prop_assert!(dbg_bridge.contains(&binding_id));

        let sync = build_sync_admission(revocations);
        let dbg_sync = format!("{sync:?}");
        prop_assert!(dbg_sync.contains("SyncAdmission"));
        let _pipeline_ref = sync.pipeline();
    }
}
