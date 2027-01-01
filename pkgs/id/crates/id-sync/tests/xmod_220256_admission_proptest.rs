#![forbid(unsafe_code)]
//! Property-based integration tests for `id_sync::admission`.
//!
//! Exercises `SyncAdmission` and `BridgeBatchAdmission` carrier domain checks,
//! chain-event payload validation, B02 envelope-key / presenting-peer /
//! distinct-author revocation enforcement, Bridge topic allow-listing, and
//! transport receipt binding checks.
//!
//! `VerifiedBridgeBatchReceipt::after_authenticated_transport` is
//! `pub(crate)` by design (the receipt is unforgeable outside `id-sync`),
//! so the Bridge receive checks drive the public `BridgeDialer` session
//! over a scripted authenticated transport instead: the dialer mints the
//! receipt internally for the exact batch it received and presents it to
//! `BridgeBatchAdmission::admit`, which is the same production path a
//! live WebSocket session takes. A bad topic or a receipt bound to other
//! bytes cannot be presented through that public surface at all (the
//! dialer always presents topic `ws` and the received bytes); those two
//! refusals are pinned here via `allows_topic` / `body_hash_hex` and
//! covered directly by the in-crate `admission.rs` / `bridge.rs` tests.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey as DialerSigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, EnvelopeError, PayloadId, SUITE_ED25519};
use id_core::waiting::WaitingLimits;
use id_events::event_store::EventStore;
use id_events::event_store::range::{Entry, Mode, Params, frames};
use id_store::admission::{
    AdmissionPipeline, LifecycleRejection, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    Reauthorizer,
};
use id_store::chain::{ChainExt, Event, sign};
use id_sync::admission::{
    BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN, SyncAdmission,
};
use id_sync::bridge::{
    BridgeDialer, BridgeLimits, BridgeStore, BridgeTransport, SessionResult, TAG_BATCH,
    TAG_CHALLENGE, TAG_HELLO, TAG_RANGE, body_hash_hex, decode_batch, encode_batch,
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

fn make_chain_event(seed: [u8; 32]) -> Result<Event, TestCaseError> {
    let key = SigningKey::from_bytes(&seed);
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

fn make_envelope(domain: &str, key: [u8; 32], payload: &[u8]) -> Result<Envelope, TestCaseError> {
    let payload_id = PayloadId::of(HashProfile::RawBlake3_256, payload)
        .map_err(|err| TestCaseError::fail(format!("PayloadId::of failed: {err:?}")))?;
    let body = Body {
        domain: domain.to_owned(),
        context: "tenant-a".to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "alice".to_owned(),
        key,
        suite: SUITE_ED25519.to_owned(),
        payload_id,
        payload_length: u64::try_from(payload.len()).unwrap_or(u64::MAX),
    };
    Ok(Envelope {
        body,
        payload: payload.to_vec(),
        signature: [0u8; 64],
    })
}

fn make_context(principal: &str) -> Result<AdmissionContext, TestCaseError> {
    AdmissionContext::new(principal, "tenant-a", "admission:write")
        .map_err(|err| TestCaseError::fail(format!("AdmissionContext::new failed: {err:?}")))
}

fn make_op_id(suffix: u64) -> Result<OperationId, TestCaseError> {
    OperationId::new(format!("op-{suffix}"))
        .map_err(|err| TestCaseError::fail(format!("OperationId::new failed: {err:?}")))
}

fn open_temp_store() -> Result<(tempfile::TempDir, EventStore), TestCaseError> {
    let dir = tempfile::tempdir()
        .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
    let store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
        .map_err(|err| TestCaseError::fail(format!("EventStore::open failed: {err}")))?;
    Ok((dir, store))
}

/// One scripted authenticated Bridge transport: inbound frames are
/// pre-queued in wire form (one tag byte + payload), outbound frames
/// are recorded and dropped. The peer identity is the fixture's
/// explicit trusted identity, as `BridgeTransport` requires.
#[derive(Debug)]
struct ScriptedTransport {
    inbound: VecDeque<Vec<u8>>,
    peer_id: String,
}

impl BridgeTransport for ScriptedTransport {
    async fn send(&mut self, _data: Vec<u8>) -> anyhow::Result<()> {
        Ok(())
    }

    async fn recv(&mut self) -> anyhow::Result<Option<Vec<u8>>> {
        Ok(self.inbound.pop_front())
    }

    fn authenticated_peer_id(&self) -> Option<&str> {
        Some(&self.peer_id)
    }
}

fn tagged(tag: u8, payload: &[u8]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(payload.len() + 1);
    frame.push(tag);
    frame.extend_from_slice(payload);
    frame
}

/// Runs one public `BridgeDialer` session whose peer announces no
/// heads, answers the range exchange with all-skip, then delivers
/// `wire_batch` as its sole `TAG_BATCH` frame. The dialer presents
/// the batch to `admission` under `dialer_binding` / topic `ws` with
/// the receipt it mints internally, so a binding mismatch or a
/// malformed batch fails the session before any store mutation.
fn run_bridge_session(
    store: &mut EventStore,
    admission: BridgeBatchAdmission,
    dialer_binding: &str,
    peer_id: &str,
    wire_batch: &[u8],
    now_ms: u64,
) -> Result<Result<SessionResult, anyhow::Error>, TestCaseError> {
    let skip = [Entry {
        upper: None,
        mode: Mode::Skip,
    }];
    let range_frames = frames(&skip, Params::default().frame_budget())
        .map_err(|err| TestCaseError::fail(format!("range frames failed: {err}")))?;
    let mut inbound = VecDeque::new();
    inbound.push_back(tagged(TAG_CHALLENGE, b"scripted-nonce"));
    inbound.push_back(tagged(TAG_HELLO, b"[]"));
    // Two all-skip flights: the dialer's opening fingerprint flight
    // is answered with skip, it replies with its own skip flight,
    // and the second skip flight closes the range exchange.
    for _ in 0..2 {
        for frame in &range_frames {
            inbound.push_back(tagged(TAG_RANGE, frame));
        }
    }
    inbound.push_back(tagged(TAG_BATCH, wire_batch));
    let mut transport = ScriptedTransport {
        inbound,
        peer_id: peer_id.to_owned(),
    };
    let mut dialer = BridgeDialer::new(
        dialer_binding.to_owned(),
        DialerSigningKey::from_bytes(&[9u8; 32]),
    )
    .with_admission(Arc::new(admission));
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .map_err(|err| TestCaseError::fail(format!("tokio runtime failed: {err}")))?;
    Ok(runtime.block_on(dialer.sync(store, &mut transport, now_ms)))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_bridge_admission_binding_and_topic_allowlist(
        binding_id in "[a-z0-9_-]{1,24}",
        topic in "[a-z0-9/_-]{0,24}",
    ) {
        prop_assert_eq!(SYNC_DOMAIN, "id/sync");
        prop_assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");
        prop_assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);

        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let admission = BridgeBatchAdmission::memory(binding_id.clone(), revocations);
        prop_assert_eq!(admission.binding_id(), binding_id.as_str());

        let expected_allowed = matches!(topic.as_str(), "ws" | "http/pull" | "http/log");
        prop_assert_eq!(admission.allows_topic(&topic), expected_allowed);
    }

    #[test]
    fn prop_sync_admission_rejects_non_sync_domain_before_store(
        domain in "[a-z/_-]{1,24}",
        author_seed in any::<[u8; 32]>(),
        now_ms in 0u64..=100_000u64,
    ) {
        prop_assume!(domain != SYNC_DOMAIN);
        let (_dir, mut store) = open_temp_store()?;
        let admission = make_sync_admission(Arc::new(Mutex::new(RevocationRegistry::new())));
        let event = make_chain_event(author_seed)?;
        let env = make_envelope(&domain, [1u8; 32], &event.bytes)?;
        let ctx = make_context("alice")?;
        let op = make_op_id(now_ms)?;

        let err = admission.admit(&mut store, op, &env, &ctx, now_ms);
        let rejected_as_domain = matches!(
            err,
            Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(
                EnvelopeError::Field { field: "domain", .. }
            )))
        );
        prop_assert!(rejected_as_domain);
    }

    #[test]
    fn prop_sync_admission_rejects_corrupt_chain_payload_before_store(
        payload in prop::collection::vec(any::<u8>(), 0..=64),
        now_ms in 0u64..=100_000u64,
    ) {
        prop_assume!(id_store::chain::decode(&payload).is_err());
        let (_dir, mut store) = open_temp_store()?;
        let admission = make_sync_admission(Arc::new(Mutex::new(RevocationRegistry::new())));
        let env = make_envelope(SYNC_DOMAIN, [2u8; 32], &payload)?;
        let ctx = make_context("alice")?;
        let op = make_op_id(now_ms)?;

        let err = admission.admit(&mut store, op, &env, &ctx, now_ms);
        let rejected_as_payload = matches!(
            err,
            Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(
                EnvelopeError::Field { field: "payload", .. }
            )))
        );
        prop_assert!(rejected_as_payload);
    }

    #[test]
    fn prop_sync_admission_enforces_b02_key_and_peer_revocation(
        peer_seed in any::<[u8; 32]>(),
        author_seed in any::<[u8; 32]>(),
        now_ms in 1u64..=100_000u64,
    ) {
        prop_assume!(peer_seed != author_seed);
        let (_dir, mut store) = open_temp_store()?;
        let peer_key = *SigningKey::from_bytes(&peer_seed).verifying_key().as_bytes();
        let event = make_chain_event(author_seed)?;
        let author_key = *event.header.verifying_key.as_bytes();
        prop_assume!(peer_key != author_key);

        let env = make_envelope(SYNC_DOMAIN, peer_key, &event.bytes)?;
        let ctx = make_context("peer-alpha")?;

        // 1. Revoked envelope key is rejected at the gate.
        let mut reg_env = RevocationRegistry::new();
        let Ok(affected_env) = reg_env.apply_revocation(RevocationRecord {
            record_id: "rev-env".to_owned(),
            subject: RevocationSubject::Key(peer_key),
            effective_from: 0,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: 0,
        }) else {
            return Err(TestCaseError::fail("apply_revocation(env key) failed"));
        };
        prop_assert!(affected_env.is_empty());
        let adm_env = make_sync_admission(Arc::new(Mutex::new(reg_env)));
        match adm_env.admit(&mut store, make_op_id(1)?, &env, &ctx, now_ms) {
            Err(LifecycleRejection::Gate(AdmissionRejection::Policy { problem })) => {
                prop_assert!(problem.contains("envelope key is revoked"));
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected revoked envelope key rejection, got {other:?}"
                )));
            }
        }

        // 2. Disabled presenting peer is rejected at the gate.
        let mut reg_peer = RevocationRegistry::new();
        let Ok(affected_peer) = reg_peer.apply_revocation(RevocationRecord {
            record_id: "rev-peer".to_owned(),
            subject: RevocationSubject::Peer("peer-alpha".to_owned()),
            effective_from: 0,
            effective_until: None,
            reason: RevocationReason::PeerCompromise,
            recorded_at: 0,
        }) else {
            return Err(TestCaseError::fail("apply_revocation(peer) failed"));
        };
        prop_assert!(affected_peer.is_empty());
        let adm_peer = make_sync_admission(Arc::new(Mutex::new(reg_peer)));
        match adm_peer.admit(&mut store, make_op_id(2)?, &env, &ctx, now_ms) {
            Err(LifecycleRejection::Gate(AdmissionRejection::Policy { problem })) => {
                prop_assert!(problem.contains("presenting peer is disabled"));
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected disabled peer rejection, got {other:?}"
                )));
            }
        }

        // 3. Revoked distinct event author key is rejected even when peer is in good standing.
        let mut reg_author = RevocationRegistry::new();
        let Ok(affected_author) = reg_author.apply_revocation(RevocationRecord {
            record_id: "rev-author".to_owned(),
            subject: RevocationSubject::Key(author_key),
            effective_from: 0,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: 0,
        }) else {
            return Err(TestCaseError::fail("apply_revocation(author key) failed"));
        };
        prop_assert!(affected_author.is_empty());
        let adm_author = make_sync_admission(Arc::new(Mutex::new(reg_author)));
        match adm_author.admit(&mut store, make_op_id(3)?, &env, &ctx, now_ms) {
            Err(LifecycleRejection::Gate(AdmissionRejection::Policy { problem })) => {
                prop_assert!(problem.contains("event author's key is revoked"));
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected revoked author key rejection, got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn prop_bridge_admission_rejects_mismatched_binding_topic_or_receipt(
        binding_id in "[a-z0-9_-]{1,16}",
        other_binding in "[a-z0-9_-]{1,16}",
        bad_topic in "[a-z0-9/_-]{1,16}",
        author_seed in any::<[u8; 32]>(),
        now_ms in 0u64..=100_000u64,
    ) {
        prop_assume!(other_binding != binding_id);
        prop_assume!(!matches!(bad_topic.as_str(), "ws" | "http/pull" | "http/log"));

        // Topic allow-list: only the three canonical receive legs are
        // admitted; a bad topic can never be presented by the public
        // dialer (it always presents "ws"), so this is its public pin.
        let admission = BridgeBatchAdmission::memory(
            binding_id.clone(),
            Arc::new(Mutex::new(RevocationRegistry::new())),
        );
        prop_assert!(!admission.allows_topic(&bad_topic));
        prop_assert!(admission.allows_topic("ws"));
        prop_assert!(admission.allows_topic("http/pull"));
        prop_assert!(admission.allows_topic("http/log"));

        // Receipt binding inputs: the receipt digest is the body hash
        // of the exact wire bytes, so other bytes never verify
        // against a receipt minted for these bytes.
        let event = make_chain_event(author_seed)?;
        let wire_batch = encode_batch(std::slice::from_ref(&event.bytes));
        let mut other_payload = wire_batch.clone();
        other_payload.push(0x42);
        prop_assert_ne!(body_hash_hex(&wire_batch), body_hash_hex(&other_payload));
        prop_assert_ne!(wire_batch.len(), other_payload.len());

        // Mismatched binding through the public session: the dialer
        // presents under `other_binding`, the admission adapter is
        // bound to `binding_id`, and the batch is refused at the
        // gate with no store mutation.
        let (_dir, mut store) = open_temp_store()?;
        let outcome = run_bridge_session(
            &mut store,
            admission,
            &other_binding,
            "peer-1",
            &wire_batch,
            now_ms,
        )?;
        match outcome {
            Ok(session) => {
                return Err(TestCaseError::fail(format!(
                    "mismatched binding must fail the session, got {session:?}"
                )));
            }
            Err(err) => {
                let rendered = format!("{err:#}");
                prop_assert!(rendered.contains(
                    "Bridge peer receipt, binding, or topic is not authorized"
                ));
            }
        }
        let heads = store
            .bridge_heads()
            .map_err(|err| TestCaseError::fail(format!("bridge_heads failed: {err}")))?;
        prop_assert!(heads.is_empty());
    }

    #[test]
    fn prop_bridge_admission_rejects_malformed_wire_batch_with_valid_receipt(
        binding_id in "[a-z0-9_-]{1,16}",
        peer_id in "[a-z0-9-]{1,16}",
        wire_batch in prop::collection::vec(any::<u8>(), 1..=48),
        now_ms in 0u64..=100_000u64,
    ) {
        prop_assume!(decode_batch(&wire_batch, &BridgeLimits::default()).is_err());
        let (_dir, mut store) = open_temp_store()?;
        let admission = BridgeBatchAdmission::memory(
            binding_id.clone(),
            Arc::new(Mutex::new(RevocationRegistry::new())),
        );
        // Matching binding and the canonical "ws" leg: the session
        // still refuses the malformed batch (the dialer decodes the
        // batch before presenting it to admission) and the store is
        // left untouched.
        let outcome = run_bridge_session(
            &mut store,
            admission,
            &binding_id,
            &peer_id,
            &wire_batch,
            now_ms,
        )?;
        prop_assert!(outcome.is_err());
        let heads = store
            .bridge_heads()
            .map_err(|err| TestCaseError::fail(format!("bridge_heads failed: {err}")))?;
        prop_assert!(heads.is_empty());
    }
}
