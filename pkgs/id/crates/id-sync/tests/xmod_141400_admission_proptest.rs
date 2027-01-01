//! Property-based integration tests for `id_sync::admission`.
//!
//! Verifies exact carrier-gate `LifecycleRejection` variants for wrong domain
//! and malformed chain payloads, all three B02 revocation denial branches
//! (envelope key, disabled presenting peer, and distinct event author key) on
//! both in-memory and durable `SyncAdmission` adapters, and `BridgeBatchAdmission`
//! memory/durable binding, topic allowlist, and `Debug` invariants.
//!
//! Refs #10192, #17198.

#![forbid(unsafe_code)]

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

fn sync_gate() -> AdmissionGate {
    AdmissionGate::new(
        GatePolicy::admitting([SYNC_DOMAIN.to_owned()]),
        StaticSignerDirectory::new(),
        ScopeBindingAuthorizer,
    )
}

fn build_sync_admission(revocations: Arc<Mutex<RevocationRegistry>>) -> SyncAdmission {
    let pipeline = AdmissionPipeline::new(
        sync_gate(),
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

    #[test]
    fn sync_admission_carrier_domain_and_payload_gate_rejections(
        wrong_domain in "[a-z0-9/_-]{1,24}".prop_filter("must not equal SYNC_DOMAIN", |d| d != SYNC_DOMAIN),
        tenant in "[a-z0-9_-]{1,16}",
        peer_seed in any::<[u8; 32]>(),
        op_bytes in any::<[u8; 32]>(),
        garbage in proptest::collection::vec(any::<u8>(), 0..48),
        now_ms in 1_000u64..=5_000_000,
    ) {
        let peer = SigningKey::from_bytes(&peer_seed);
        let peer_pub = *peer.verifying_key().as_bytes();
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let admission = build_sync_admission(revocations);

        let dir = tempfile::tempdir().map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let ctx = AdmissionContext::new(hex_encode(&peer_pub), &tenant, "admission:write")
            .map_err(|err| TestCaseError::fail(format!("{err:?}")))?;

        let op_domain = OperationId::new(hex_encode(&op_bytes))
            .map_err(|err| TestCaseError::fail(format!("{err:?}")))?;
        let wrong_dom_env = make_envelope(&wrong_domain, &tenant, peer_pub, &garbage)?;
        let dom_res = admission.admit(&mut store, op_domain, &wrong_dom_env, &ctx, now_ms);
        let dom_malformed = matches!(
            dom_res,
            Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(
                EnvelopeError::Field { field: "domain", .. }
            )))
        );
        prop_assert!(dom_malformed);

        let op_payload = OperationId::new(hex_encode(&op_bytes))
            .map_err(|err| TestCaseError::fail(format!("{err:?}")))?;
        let bad_payload_env = make_envelope(SYNC_DOMAIN, &tenant, peer_pub, &garbage)?;
        let pay_res = admission.admit(&mut store, op_payload, &bad_payload_env, &ctx, now_ms);
        let pay_malformed = matches!(
            pay_res,
            Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(
                EnvelopeError::Field { field: "payload", .. }
            )))
        );
        prop_assert!(pay_malformed);
    }

    #[test]
    fn sync_admission_b02_revocation_matrix_blocks_key_peer_and_author(
        author_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        op_bytes in any::<[u8; 32]>(),
        mode in 0u8..3u8,
        use_durable in any::<bool>(),
        now_ms in 1_000u64..=5_000_000,
    ) {
        let author = SigningKey::from_bytes(&author_seed);
        let author_pub = *author.verifying_key().as_bytes();
        let peer = SigningKey::from_bytes(&peer_seed);
        let peer_pub = *peer.verifying_key().as_bytes();
        prop_assume!(author_pub != peer_pub);

        let event = sign(&author, 0, None, None, minimal_ext())
            .map_err(|err| TestCaseError::fail(format!("{err:?}")))?;
        let peer_id = hex_encode(&peer_pub);

        let mut registry = RevocationRegistry::new();
        let (subject, reason, expected_substr) = match mode {
            0 => (
                RevocationSubject::Key(peer_pub),
                RevocationReason::KeyCompromise,
                "envelope key",
            ),
            1 => (
                RevocationSubject::Peer(peer_id.clone()),
                RevocationReason::PeerCompromise,
                "presenting peer",
            ),
            _ => (
                RevocationSubject::Key(author_pub),
                RevocationReason::KeyCompromise,
                "author",
            ),
        };
        let rev_res = registry.apply_revocation(RevocationRecord {
            record_id: format!("rev-141400-{mode}"),
            subject,
            effective_from: 0,
            effective_until: None,
            reason,
            recorded_at: 0,
        });
        prop_assert!(rev_res.is_ok());

        let store_dir = tempfile::tempdir().map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let durable_dir =
            tempfile::tempdir().map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let revocations = Arc::new(Mutex::new(registry));
        let admission = if use_durable {
            SyncAdmission::durable(
                durable_dir.path(),
                sync_gate(),
                Arc::new(AllowAllReauthorizer),
                revocations,
            )
        } else {
            build_sync_admission(revocations)
        };

        let mut store = EventStore::open(store_dir.path(), WaitingLimits::default(), 0)
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let ctx = AdmissionContext::new(peer_id, "tenant-141400", "admission:write")
            .map_err(|err| TestCaseError::fail(format!("{err:?}")))?;
        let env = make_envelope(SYNC_DOMAIN, "tenant-141400", peer_pub, &event.bytes)?;
        let op = OperationId::new(hex_encode(&op_bytes))
            .map_err(|err| TestCaseError::fail(format!("{err:?}")))?;

        let res = admission.admit(&mut store, op, &env, &ctx, now_ms);
        match res {
            Err(LifecycleRejection::Gate(AdmissionRejection::Policy { problem })) => {
                prop_assert!(
                    problem.contains(expected_substr),
                    "expected problem containing {expected_substr:?}, got {problem:?}"
                );
            }
            other => {
                prop_assert!(
                    false,
                    "expected Policy gate rejection for mode {mode}, got {other:?}"
                );
            }
        }
    }

    #[test]
    fn bridge_batch_admission_memory_and_durable_invariants(
        binding_id in "[a-zA-Z0-9:._-]{1,36}",
        other_topic in "[a-z0-9/_-]{1,28}",
    ) {
        prop_assume!(
            other_topic != "ws" && other_topic != "http/pull" && other_topic != "http/log"
        );
        prop_assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);

        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let mem = BridgeBatchAdmission::memory(binding_id.clone(), Arc::clone(&revocations));
        let dir = tempfile::tempdir().map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let dur = BridgeBatchAdmission::durable(dir.path(), binding_id.clone(), revocations);

        for adapter in [&mem, &dur] {
            prop_assert_eq!(adapter.binding_id(), binding_id.as_str());
            prop_assert!(adapter.allows_topic("ws"));
            prop_assert!(adapter.allows_topic("http/pull"));
            prop_assert!(adapter.allows_topic("http/log"));
            prop_assert!(!adapter.allows_topic(&other_topic));

            let dbg = format!("{adapter:?}");
            prop_assert!(dbg.contains("BridgeBatchAdmission"));
            prop_assert!(dbg.contains(&binding_id));
        }
    }
}
