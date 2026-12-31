//! Complementary property-based integration tests for `id_sync::envelope`
//! (Refs #10192, Refs #8843, Refs #4406).
//!
//! Exercises `FriendEnvelopeAdmission` and `SignedBody` invariants not covered
//! by existing `Envelope::signed`/`verify` tests:
//! - `FriendEnvelopeAdmission::new` commits valid carriers and replays
//!   idempotently (`AlreadyCommitted`) without re-invoking the commit callback.
//! - Wrong carrier domain and non-envelope JSON payloads are rejected at the
//!   carrier gate (`EnvelopeError::Field`) before any commit runs.
//! - Outer-carrier vs. inner-envelope signer mismatch (`SignerBinding`) and
//!   tampered inner signatures (`BadSignature`) are rejected before commit.
//! - `FriendEnvelopeAdmission::durable` propagates commit callback errors
//!   without recording completion, and persists committed operations across
//!   adapter restarts.
//! - `Envelope::body()` serializes `"request":null` when `request` is `None`,
//!   uppercase-hex `from` signs and verifies, and `FriendEnvelopeAdmission`
//!   `Debug` formatting is non-exhaustive.

use std::fmt::Write as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{
    Body, Envelope as SignedEnvelope, EnvelopeError, PayloadId, SUITE_ED25519,
};
use id_store::admission::{
    AdmissionPipeline, LifecycleRejection, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    Reauthorizer,
};
use id_sync::envelope::{
    Envelope, EnvelopeKind, FRIEND_ENVELOPE_DOMAIN, FriendEnvelopeAdmission,
    FriendEnvelopeAdmissionOutcome,
};
use proptest::prelude::*;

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

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn hex_upper(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02X}");
    }
    out
}

fn arb_kind() -> impl Strategy<Value = EnvelopeKind> {
    prop_oneof![
        Just(EnvelopeKind::FriendRequest),
        Just(EnvelopeKind::FriendAccept),
    ]
}

fn make_gate(signer_id: &str, key: &SigningKey) -> AdmissionGate {
    let mut directory = StaticSignerDirectory::new();
    directory.register(signer_id, key.verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([FRIEND_ENVELOPE_DOMAIN.to_owned()]),
        directory,
        ScopeBindingAuthorizer,
    )
}

fn make_memory_admission(signer_id: &str, key: &SigningKey) -> FriendEnvelopeAdmission {
    let gate = make_gate(signer_id, key);
    let pipeline = AdmissionPipeline::new(
        gate,
        Arc::new(AllowReauthorizer),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    FriendEnvelopeAdmission::new(pipeline)
}

fn sign_carrier(
    key: &SigningKey,
    signer_id: &str,
    domain: &str,
    scope: &str,
    payload: Vec<u8>,
) -> Result<SignedEnvelope, TestCaseError> {
    let payload_id = PayloadId::of(HashProfile::RawBlake3_256, &payload)
        .map_err(|err| TestCaseError::fail(format!("payload_id: {err}")))?;
    let payload_length = u64::try_from(payload.len())
        .map_err(|err| TestCaseError::fail(format!("payload_length: {err}")))?;
    let body = Body {
        domain: domain.to_owned(),
        context: scope.to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer_id.to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id,
        payload_length,
    };
    SignedEnvelope::sign(body, payload, key)
        .map_err(|err| TestCaseError::fail(format!("SignedEnvelope::sign: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn prop_friend_envelope_admission_commits_and_replays_idempotently(
        key_bytes in any::<[u8; 32]>(),
        kind in arb_kind(),
        to in "[0-9a-f]{16,32}",
        audience in "[a-z0-9._-]{1,20}",
        request in proptest::option::of("[0-9a-f]{16,24}"),
        at in any::<u64>(),
        op_suffix in "[a-z0-9_-]{4,16}",
        commit_tag in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let from = hex_lower(&key.verifying_key().to_bytes());
        let friend_env = Envelope::signed(&key, kind, &from, &to, &audience, request.as_deref(), at)
            .map_err(|err| TestCaseError::fail(format!("Envelope::signed: {err}")))?;
        let payload = serde_json::to_vec(&friend_env)
            .map_err(|err| TestCaseError::fail(format!("serialize friend_env: {err}")))?;

        let carrier = sign_carrier(&key, &from, FRIEND_ENVELOPE_DOMAIN, &audience, payload)?;
        let context = AdmissionContext::new(&from, &audience, "admission:write")
            .map_err(|err| TestCaseError::fail(format!("AdmissionContext::new: {err}")))?;
        let op_id = OperationId::new(format!("friend-op-{op_suffix}"))
            .map_err(|err| TestCaseError::fail(format!("OperationId::new: {err}")))?;

        let admission = make_memory_admission(&from, &key);
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_first = Arc::clone(&calls);

        let first = admission
            .admit(op_id.clone(), &carrier, &context, |verified| {
                calls_first.fetch_add(1, Ordering::SeqCst);
                if verified == &friend_env {
                    Ok(commit_tag)
                } else {
                    Err("verified envelope mismatch".to_owned())
                }
            })
            .map_err(|err| TestCaseError::fail(format!("first admit failed: {err:?}")))?;

        let first_receipt = match first {
            FriendEnvelopeAdmissionOutcome::Committed {
                receipt,
                envelope,
                result,
                ..
            } => {
                prop_assert_eq!(envelope, friend_env);
                prop_assert_eq!(result, commit_tag);
                receipt
            }
            FriendEnvelopeAdmissionOutcome::AlreadyCommitted { .. } => {
                return Err(TestCaseError::fail("expected Committed on first admit"));
            }
        };
        prop_assert_eq!(calls.load(Ordering::SeqCst), 1);

        // Replaying the same operation_id returns AlreadyCommitted without calling commit.
        let calls_replay = Arc::clone(&calls);
        let replay = admission
            .admit(op_id, &carrier, &context, |_| {
                calls_replay.fetch_add(1, Ordering::SeqCst);
                Ok(0u64)
            })
            .map_err(|err| TestCaseError::fail(format!("replay admit failed: {err:?}")))?;

        match replay {
            FriendEnvelopeAdmissionOutcome::AlreadyCommitted { receipt } => {
                prop_assert_eq!(receipt, first_receipt);
            }
            FriendEnvelopeAdmissionOutcome::Committed { .. } => {
                return Err(TestCaseError::fail("expected AlreadyCommitted on replay"));
            }
        }
        prop_assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn prop_friend_envelope_admission_rejects_wrong_domain_and_malformed_payload(
        key_bytes in any::<[u8; 32]>(),
        bad_domain in "[a-z0-9/_-]{3,24}",
        bad_payload in prop::collection::vec(any::<u8>(), 0..=48),
        scope in "[a-z0-9._-]{2,16}",
        op_suffix in "[a-z0-9_-]{4,12}",
    ) {
        prop_assume!(bad_domain != FRIEND_ENVELOPE_DOMAIN);
        prop_assume!(serde_json::from_slice::<Envelope>(&bad_payload).is_err());

        let key = SigningKey::from_bytes(&key_bytes);
        let from = hex_lower(&key.verifying_key().to_bytes());
        let admission = make_memory_admission(&from, &key);
        let context = AdmissionContext::new(&from, &scope, "admission:write")
            .map_err(|err| TestCaseError::fail(format!("AdmissionContext::new: {err}")))?;
        let op_id = OperationId::new(format!("bad-op-{op_suffix}"))
            .map_err(|err| TestCaseError::fail(format!("OperationId::new: {err}")))?;

        let wrong_domain_carrier = sign_carrier(&key, &from, &bad_domain, &scope, b"{}".to_vec())?;
        let calls = AtomicUsize::new(0);
        let err_domain = admission.admit(op_id.clone(), &wrong_domain_carrier, &context, |_| {
            calls.fetch_add(1, Ordering::SeqCst);
            Ok(())
        });
        let domain_rejected = matches!(
            err_domain,
            Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(
                EnvelopeError::Field { field: "domain", .. }
            )))
        );
        prop_assert!(domain_rejected, "unexpected domain error: {err_domain:?}");
        prop_assert_eq!(calls.load(Ordering::SeqCst), 0);

        let bad_payload_carrier =
            sign_carrier(&key, &from, FRIEND_ENVELOPE_DOMAIN, &scope, bad_payload)?;
        let err_payload = admission.admit(op_id, &bad_payload_carrier, &context, |_| {
            calls.fetch_add(1, Ordering::SeqCst);
            Ok(())
        });
        let payload_rejected = matches!(
            err_payload,
            Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(
                EnvelopeError::Field { field: "payload", .. }
            )))
        );
        prop_assert!(payload_rejected, "unexpected payload error: {err_payload:?}");
        prop_assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn prop_friend_envelope_admission_rejects_signer_mismatch_and_tampered_inner_sig(
        key_a_bytes in any::<[u8; 32]>(),
        key_b_bytes in any::<[u8; 32]>(),
        scope in "[a-z0-9._-]{2,16}",
        at in any::<u64>(),
        op_suffix in "[a-z0-9_-]{4,12}",
    ) {
        let key_a = SigningKey::from_bytes(&key_a_bytes);
        let key_b = SigningKey::from_bytes(&key_b_bytes);
        let from_a = hex_lower(&key_a.verifying_key().to_bytes());
        let from_b = hex_lower(&key_b.verifying_key().to_bytes());
        prop_assume!(from_a != from_b);

        let admission = make_memory_admission(&from_a, &key_a);
        let context = AdmissionContext::new(&from_a, &scope, "admission:write")
            .map_err(|err| TestCaseError::fail(format!("AdmissionContext::new: {err}")))?;
        let op_id = OperationId::new(format!("sig-op-{op_suffix}"))
            .map_err(|err| TestCaseError::fail(format!("OperationId::new: {err}")))?;

        // 1. Inner envelope signed by key_b inside carrier signed by key_a -> SignerBinding.
        let inner_b = Envelope::signed(&key_b, EnvelopeKind::FriendRequest, &from_b, &from_a, &scope, None, at)
            .map_err(|err| TestCaseError::fail(format!("Envelope::signed b: {err}")))?;
        let payload_b = serde_json::to_vec(&inner_b)
            .map_err(|err| TestCaseError::fail(format!("serialize b: {err}")))?;
        let carrier_mismatch = sign_carrier(&key_a, &from_a, FRIEND_ENVELOPE_DOMAIN, &scope, payload_b)?;
        let err_bind = admission.admit(op_id.clone(), &carrier_mismatch, &context, |_| Ok(()));
        let bind_rejected = matches!(
            err_bind,
            Err(LifecycleRejection::Gate(AdmissionRejection::SignerBinding { .. }))
        );
        prop_assert!(bind_rejected, "expected SignerBinding, got {err_bind:?}");

        // 2. Inner envelope matches key_a but has a tampered signature -> BadSignature.
        let mut inner_a = Envelope::signed(&key_a, EnvelopeKind::FriendAccept, &from_a, &from_b, &scope, None, at)
            .map_err(|err| TestCaseError::fail(format!("Envelope::signed a: {err}")))?;
        inner_a.signature = if inner_a.signature.starts_with('0') {
            format!("f{}", inner_a.signature.get(1..).unwrap_or(""))
        } else {
            format!("0{}", inner_a.signature.get(1..).unwrap_or(""))
        };
        let payload_bad_sig = serde_json::to_vec(&inner_a)
            .map_err(|err| TestCaseError::fail(format!("serialize bad sig: {err}")))?;
        let carrier_bad_sig = sign_carrier(&key_a, &from_a, FRIEND_ENVELOPE_DOMAIN, &scope, payload_bad_sig)?;
        let err_sig = admission.admit(op_id, &carrier_bad_sig, &context, |_| Ok(()));
        let sig_rejected = matches!(
            err_sig,
            Err(LifecycleRejection::Gate(AdmissionRejection::BadSignature))
        );
        prop_assert!(sig_rejected, "expected BadSignature, got {err_sig:?}");
    }

    #[test]
    fn prop_signed_body_serializes_null_request_and_uppercase_hex_sender_verifies(
        key_bytes in any::<[u8; 32]>(),
        kind in arb_kind(),
        to in "[0-9a-f]{16,32}",
        audience in "[a-z0-9._-]{1,20}",
        at in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let from_upper = hex_upper(&key.verifying_key().to_bytes());
        let env = Envelope::signed(&key, kind, &from_upper, &to, &audience, None, at)
            .map_err(|err| TestCaseError::fail(format!("Envelope::signed upper: {err}")))?;
        env.verify()
            .map_err(|err| TestCaseError::fail(format!("Envelope::verify upper: {err}")))?;

        let body_json = serde_json::to_string(&env.body())
            .map_err(|err| TestCaseError::fail(format!("serialize SignedBody: {err}")))?;
        prop_assert!(body_json.contains("\"request\":null"));

        let admission = make_memory_admission(&from_upper, &key);
        let dbg = format!("{admission:?}");
        prop_assert!(dbg.contains("FriendEnvelopeAdmission"));
        prop_assert!(dbg.ends_with(".. }"), "expected non-exhaustive Debug ending");
        let _pipeline_ref = admission.pipeline();
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(6))]

    #[test]
    fn prop_friend_envelope_admission_durable_persists_across_restart_and_propagates_commit_err(
        key_bytes in any::<[u8; 32]>(),
        scope in "[a-z0-9._-]{2,16}",
        at in any::<u64>(),
        op_suffix in "[a-z0-9_-]{4,12}",
        err_msg in "[a-z0-9 _-]{3,20}",
    ) {
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let key = SigningKey::from_bytes(&key_bytes);
        let from = hex_lower(&key.verifying_key().to_bytes());
        let friend_env = Envelope::signed(&key, EnvelopeKind::FriendRequest, &from, &from, &scope, None, at)
            .map_err(|err| TestCaseError::fail(format!("Envelope::signed: {err}")))?;
        let payload = serde_json::to_vec(&friend_env)
            .map_err(|err| TestCaseError::fail(format!("serialize: {err}")))?;
        let carrier = sign_carrier(&key, &from, FRIEND_ENVELOPE_DOMAIN, &scope, payload)?;
        let context = AdmissionContext::new(&from, &scope, "admission:write")
            .map_err(|err| TestCaseError::fail(format!("AdmissionContext::new: {err}")))?;
        let op_id = OperationId::new(format!("durable-op-{op_suffix}"))
            .map_err(|err| TestCaseError::fail(format!("OperationId::new: {err}")))?;

        let durable1 = FriendEnvelopeAdmission::durable(
            dir.path(),
            make_gate(&from, &key),
            Arc::new(AllowReauthorizer),
        );

        // A failing commit propagates CommitFailed and does not mark the op committed.
        let fail_res = durable1.admit(op_id.clone(), &carrier, &context, |_| {
            Err::<(), String>(err_msg.clone())
        });
        let is_commit_failed = matches!(fail_res, Err(LifecycleRejection::CommitFailed { .. }));
        prop_assert!(is_commit_failed, "expected CommitFailed, got {fail_res:?}");

        // Retrying with a succeeding commit commits cleanly.
        let ok_res = durable1
            .admit(op_id.clone(), &carrier, &context, |_| Ok(42u32))
            .map_err(|err| TestCaseError::fail(format!("durable commit failed: {err:?}")))?;
        prop_assert!(matches!(
            ok_res,
            FriendEnvelopeAdmissionOutcome::Committed { result: 42u32, .. }
        ), "expected FriendEnvelopeAdmissionOutcome::Committed");

        // Fresh durable adapter over the same directory recognizes the replay.
        let durable2 = FriendEnvelopeAdmission::durable(
            dir.path(),
            make_gate(&from, &key),
            Arc::new(AllowReauthorizer),
        );
        let replay_res = durable2
            .admit(op_id, &carrier, &context, |_| Ok(99u32))
            .map_err(|err| TestCaseError::fail(format!("durable replay failed: {err:?}")))?;
        prop_assert!(matches!(
            replay_res,
            FriendEnvelopeAdmissionOutcome::AlreadyCommitted { .. }
        ), "expected FriendEnvelopeAdmissionOutcome::AlreadyCommitted");
    }
}
