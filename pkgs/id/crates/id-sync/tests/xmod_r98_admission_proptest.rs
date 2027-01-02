//! ABI.md drift audit (Run 264, 2027-01-02T05:14:11Z, model: Gemini [generic]):
//! Pure Rust host-side property test covering `id_sync::admission`.
//! Verified zero FFI exports or Roc platform ABI symbols (`roc-web-wasm`/`roc-world` ABI.md); no code drift.
//!
//! Property-based tests for `id_sync::admission`.
//!
//! Covers `BridgeBatchAdmission::memory` binding preservation and receive-leg
//! topic allowlisting, `SyncAdmission` domain and malformed-carrier refusal,
//! B02 key-revocation refusal on inbound sync events, and domain constant
//! separation.
//!
//! Refs #4406, #10192, #17198.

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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `BridgeBatchAdmission::memory` preserves `binding_id()`, permits the
    /// three canonical Bridge receive legs, and rejects arbitrary other topics.
    #[test]
    fn prop_bridge_batch_admission_memory_binding_and_allowed_topics(
        binding_id in "[a-zA-Z0-9._-]{1,32}",
        other_topic in "[a-z0-9/_-]{1,24}",
    ) {
        prop_assume!(other_topic != "ws" && other_topic != "http/pull" && other_topic != "http/log");
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let bridge = BridgeBatchAdmission::memory(binding_id.clone(), revocations);

        prop_assert_eq!(bridge.binding_id(), binding_id.as_str());
        prop_assert!(bridge.allows_topic("ws"));
        prop_assert!(bridge.allows_topic("http/pull"));
        prop_assert!(bridge.allows_topic("http/log"));
        prop_assert!(!bridge.allows_topic(&other_topic));
    }

    /// `SyncAdmission::admit` rejects envelopes outside `SYNC_DOMAIN` and
    /// rejects malformed non-chain payloads cleanly without panicking.
    #[test]
    fn prop_sync_admission_rejects_wrong_domain_and_malformed_payload(
        peer_seed in any::<[u8; 32]>(),
        wrong_domain in "[a-z0-9/_-]{1,24}",
        garbage in prop::collection::vec(any::<u8>(), 0..64),
        op_id_bytes in any::<[u8; 32]>(),
        now_ms in 1_000u64..=100_000,
    ) {
        prop_assume!(wrong_domain != SYNC_DOMAIN);
        let peer = SigningKey::from_bytes(&peer_seed);
        let peer_pub = *peer.verifying_key().as_bytes();
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let admission = build_sync_admission(revocations);
        let dir = tempfile::tempdir().map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;

        let Ok(ctx) = AdmissionContext::new(
            hex_encode(&peer_pub),
            "tenant-a",
            "admission:write",
        ) else {
            prop_assert!(false, "AdmissionContext::new failed");
            return Ok(());
        };

        let wrong_dom_env = make_envelope(&wrong_domain, "tenant-a", peer_pub, &garbage)?;
        let res_dom = admission.admit(
            &mut store,
            OperationId::new(hex_encode(&op_id_bytes))
                .map_err(|err| TestCaseError::fail(format!("{err}")))?,
            &wrong_dom_env,
            &ctx,
            now_ms,
        );
        prop_assert!(res_dom.is_err());

        let bad_payload_env = make_envelope(SYNC_DOMAIN, "tenant-a", peer_pub, &garbage)?;
        let res_payload = admission.admit(
            &mut store,
            OperationId::new(hex_encode(&op_id_bytes))
                .map_err(|err| TestCaseError::fail(format!("{err}")))?,
            &bad_payload_env,
            &ctx,
            now_ms,
        );
        prop_assert!(res_payload.is_err());
    }

    /// An envelope carrying a signed chain event whose author key is revoked in
    /// the shared B02 `RevocationRegistry` is rejected by `SyncAdmission::admit`.
    #[test]
    fn prop_sync_admission_revoked_author_rejected(
        author_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        op_id_bytes in any::<[u8; 32]>(),
        now_ms in 1_000u64..=100_000,
    ) {
        let author = SigningKey::from_bytes(&author_seed);
        let author_pub = *author.verifying_key().as_bytes();
        let peer = SigningKey::from_bytes(&peer_seed);
        let peer_pub = *peer.verifying_key().as_bytes();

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
        let Ok(event) = sign(&author, 0, None, None, ext) else {
            prop_assert!(false, "chain::sign failed");
            return Ok(());
        };

        let mut registry = RevocationRegistry::new();
        let rev_res = registry.apply_revocation(RevocationRecord {
            record_id: "rev-author".to_owned(),
            subject: RevocationSubject::Key(author_pub),
            effective_from: 0,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: 0,
        });
        prop_assert!(rev_res.is_ok());

        let revocations = Arc::new(Mutex::new(registry));
        let admission = build_sync_admission(revocations);
        let dir = tempfile::tempdir().map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let Ok(ctx) = AdmissionContext::new(
            hex_encode(&peer_pub),
            "tenant-a",
            "admission:write",
        ) else {
            prop_assert!(false, "AdmissionContext::new failed");
            return Ok(());
        };

        let env = make_envelope(SYNC_DOMAIN, "tenant-a", peer_pub, &event.bytes)?;
        let res = admission.admit(
            &mut store,
            OperationId::new(hex_encode(&op_id_bytes))
                .map_err(|err| TestCaseError::fail(format!("{err}")))?,
            &env,
            &ctx,
            now_ms,
        );
        prop_assert!(res.is_err());
    }

    /// `SYNC_DOMAIN` and `BRIDGE_ADMISSION_DOMAIN` are distinct, non-empty ASCII
    /// domain identifiers.
    #[test]
    fn prop_domain_constants_distinct_and_nonempty(_unit in Just(())) {
        prop_assert!(!SYNC_DOMAIN.is_empty());
        prop_assert!(!BRIDGE_ADMISSION_DOMAIN.is_empty());
        prop_assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);
        prop_assert!(SYNC_DOMAIN.is_ascii());
        prop_assert!(BRIDGE_ADMISSION_DOMAIN.is_ascii());
    }
}
