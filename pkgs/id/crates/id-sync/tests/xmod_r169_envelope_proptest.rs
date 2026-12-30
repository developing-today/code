//! Property-based tests for `id_sync::envelope` (`Envelope::signed`,
//! `Envelope::verify`, JSON serde `deny_unknown_fields`, and
//! `FriendEnvelopeAdmission` carrier-gate enforcement).
//!
//! Refs #10192, #4406, #8843.

use std::fmt::Write as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope as SignedEnvelope, PayloadId, SUITE_ED25519};
use id_store::admission::{
    AdmissionPipeline, LifecycleRejection, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    Reauthorizer,
};
use id_sync::envelope::{
    Envelope, EnvelopeKind, FRIEND_ENVELOPE_DOMAIN, FriendEnvelopeAdmission,
};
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
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn arb_kind() -> impl Strategy<Value = EnvelopeKind> {
    prop_oneof![
        Just(EnvelopeKind::FriendRequest),
        Just(EnvelopeKind::FriendAccept),
    ]
}

fn build_admission() -> FriendEnvelopeAdmission {
    let gate = AdmissionGate::new(
        GatePolicy::admitting([FRIEND_ENVELOPE_DOMAIN.to_owned()]),
        StaticSignerDirectory::new(),
        ScopeBindingAuthorizer,
    );
    let pipeline = AdmissionPipeline::new(
        gate,
        Arc::new(AllowAllReauthorizer),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    FriendEnvelopeAdmission::new(pipeline)
}

fn make_carrier(
    domain: &str,
    tenant: &str,
    key: [u8; 32],
    payload: &[u8],
) -> Result<SignedEnvelope, TestCaseError> {
    let payload_id = PayloadId::of(HashProfile::RawBlake3_256, payload)
        .map_err(|err| TestCaseError::fail(format!("PayloadId::of failed: {err}")))?;
    let payload_length = u64::try_from(payload.len())
        .map_err(|err| TestCaseError::fail(format!("payload_length overflow: {err}")))?;
    Ok(SignedEnvelope {
        body: Body {
            domain: domain.to_owned(),
            context: tenant.to_owned(),
            subject: None,
            graph: None,
            predecessor: None,
            signer_id: hex_encode(&key),
            key,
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

proptest! {
    #[test]
    fn signed_envelope_verifies_and_json_roundtrips(
        seed in any::<[u8; 32]>(),
        kind in arb_kind(),
        to in "[a-z0-9_-]{1,32}",
        audience in "[a-z0-9._-]{1,32}",
        request in prop::option::of("[a-z0-9_-]{1,32}"),
        at in any::<u64>(),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let from = hex_encode(&sk.verifying_key().to_bytes());
        let env = Envelope::signed(&sk, kind, &from, &to, &audience, request.as_deref(), at)
            .map_err(|err| TestCaseError::fail(format!("Envelope::signed failed: {err}")))?;

        prop_assert_eq!(env.id.len(), 32);
        prop_assert_eq!(env.signature.len(), 128);
        prop_assert!(env.verify().is_ok());

        let json = serde_json::to_string(&env)
            .map_err(|err| TestCaseError::fail(format!("serde_json::to_string failed: {err}")))?;
        let decoded: Envelope = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("serde_json::from_str failed: {err}")))?;
        prop_assert_eq!(&decoded, &env);
        prop_assert!(decoded.verify().is_ok());
    }

    #[test]
    fn signed_rejects_mismatched_or_malformed_sender(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        bad_str in "[g-z!@#]{0,20}",
        kind in arb_kind(),
        at in any::<u64>(),
    ) {
        let sk_a = SigningKey::from_bytes(&seed_a);
        let sk_b = SigningKey::from_bytes(&seed_b);
        let from_b = hex_encode(&sk_b.verifying_key().to_bytes());
        prop_assume!(sk_a.verifying_key().to_bytes() != sk_b.verifying_key().to_bytes());

        let err_mismatch = Envelope::signed(&sk_a, kind, &from_b, "peer", "world", None, at);
        prop_assert!(err_mismatch.is_err());

        let err_bad = Envelope::signed(&sk_a, kind, &bad_str, "peer", "world", None, at);
        prop_assert!(err_bad.is_err());
    }

    #[test]
    fn tampering_any_signed_field_invalidates_verify(
        seed in any::<[u8; 32]>(),
        kind in arb_kind(),
        to in "[a-z0-9]{1,24}",
        audience in "[a-z0-9]{1,24}",
        at in 0_u64..u64::MAX - 1,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let from = hex_encode(&sk.verifying_key().to_bytes());
        let base = Envelope::signed(&sk, kind, &from, &to, &audience, Some("req-1"), at)
            .map_err(|err| TestCaseError::fail(format!("Envelope::signed failed: {err}")))?;

        let mut flipped_kind = base.clone();
        flipped_kind.kind = match base.kind {
            EnvelopeKind::FriendRequest => EnvelopeKind::FriendAccept,
            EnvelopeKind::FriendAccept => EnvelopeKind::FriendRequest,
        };
        prop_assert!(flipped_kind.verify().is_err());

        let mut bumped_at = base.clone();
        bumped_at.at = base.at.wrapping_add(1);
        prop_assert!(bumped_at.verify().is_err());

        let mut changed_to = base.clone();
        changed_to.to.push('x');
        prop_assert!(changed_to.verify().is_err());

        let mut changed_aud = base.clone();
        changed_aud.audience.push('z');
        prop_assert!(changed_aud.verify().is_err());

        let mut changed_req = base;
        changed_req.request = None;
        prop_assert!(changed_req.verify().is_err());
    }

    #[test]
    fn envelope_json_rejects_unknown_fields(
        seed in any::<[u8; 32]>(),
        extra_key in "[a-z]{3,16}".prop_filter(
            "must not collide with known Envelope fields",
            |k| !matches!(
                k.as_str(),
                "kind" | "from" | "to" | "audience" | "id" | "request" | "at" | "signature"
            ),
        ),
        extra_val in "[a-z0-9]{1,16}",
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let from = hex_encode(&sk.verifying_key().to_bytes());
        let env = Envelope::signed(&sk, EnvelopeKind::FriendRequest, &from, "bob", "w1", None, 42)
            .map_err(|err| TestCaseError::fail(format!("Envelope::signed failed: {err}")))?;
        let mut value = serde_json::to_value(&env)
            .map_err(|err| TestCaseError::fail(format!("to_value failed: {err}")))?;
        let obj = value
            .as_object_mut()
            .ok_or_else(|| TestCaseError::fail("expected JSON object"))?;
        obj.insert(extra_key, serde_json::Value::String(extra_val));
        prop_assert!(serde_json::from_value::<Envelope>(value).is_err());
    }

    #[test]
    fn friend_envelope_admission_refuses_foreign_domain_and_bad_json(
        domain in "[a-z0-9/_-]{1,24}".prop_filter(
            "must not equal FRIEND_ENVELOPE_DOMAIN",
            |d| d != FRIEND_ENVELOPE_DOMAIN,
        ),
        garbage in prop::collection::vec(any::<u8>(), 0..64),
        seed in any::<[u8; 32]>(),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let from = hex_encode(&vk);
        let env = Envelope::signed(&sk, EnvelopeKind::FriendRequest, &from, "bob", "w1", None, 1)
            .map_err(|err| TestCaseError::fail(format!("Envelope::signed failed: {err}")))?;
        let valid_payload = serde_json::to_vec(&env)
            .map_err(|err| TestCaseError::fail(format!("to_vec failed: {err}")))?;

        let admission = build_admission();
        let ctx = make_context(&from, "tenant-r169")?;
        let commits = AtomicUsize::new(0);

        let foreign = make_carrier(&domain, "tenant-r169", vk, &valid_payload)?;
        let res_foreign = admission.admit(
            make_op_id("op-r169-foreign")?,
            &foreign,
            &ctx,
            |_| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(())
            },
        );
        prop_assert!(matches!(
            res_foreign,
            Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(_)))
        ));

        let bad_json = make_carrier(FRIEND_ENVELOPE_DOMAIN, "tenant-r169", vk, &garbage)?;
        let res_bad = admission.admit(
            make_op_id("op-r169-badjson")?,
            &bad_json,
            &ctx,
            |_| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(())
            },
        );
        prop_assert!(matches!(
            res_bad,
            Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(_)))
        ));
        prop_assert_eq!(commits.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn friend_envelope_admission_refuses_carrier_signer_mismatch(
        seed_sender in any::<[u8; 32]>(),
        seed_carrier in any::<[u8; 32]>(),
    ) {
        let sk_sender = SigningKey::from_bytes(&seed_sender);
        let sk_carrier = SigningKey::from_bytes(&seed_carrier);
        let vk_sender = sk_sender.verifying_key().to_bytes();
        let vk_carrier = sk_carrier.verifying_key().to_bytes();
        prop_assume!(vk_sender != vk_carrier);

        let from = hex_encode(&vk_sender);
        let env = Envelope::signed(&sk_sender, EnvelopeKind::FriendAccept, &from, "bob", "w1", None, 7)
            .map_err(|err| TestCaseError::fail(format!("Envelope::signed failed: {err}")))?;
        let payload = serde_json::to_vec(&env)
            .map_err(|err| TestCaseError::fail(format!("to_vec failed: {err}")))?;

        let admission = build_admission();
        let carrier = make_carrier(FRIEND_ENVELOPE_DOMAIN, "tenant-r169", vk_carrier, &payload)?;
        let ctx = make_context(&hex_encode(&vk_carrier), "tenant-r169")?;
        let res = admission.admit(make_op_id("op-r169-mismatch")?, &carrier, &ctx, |_| Ok(()));
        prop_assert!(
            matches!(
                res,
                Err(LifecycleRejection::Gate(AdmissionRejection::SignerBinding { .. }))
            ),
            "expected SignerBinding gate rejection"
        );
    }

    #[test]
    fn friend_envelope_admission_durable_refuses_bad_inner_signature(
        seed in any::<[u8; 32]>(),
    ) {
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let gate = AdmissionGate::new(
            GatePolicy::admitting([FRIEND_ENVELOPE_DOMAIN.to_owned()]),
            StaticSignerDirectory::new(),
            ScopeBindingAuthorizer,
        );
        let admission =
            FriendEnvelopeAdmission::durable(dir.path(), gate, Arc::new(AllowAllReauthorizer));
        let admission_debug = format!("{admission:?}");
        prop_assert!(admission_debug.contains("FriendEnvelopeAdmission"));

        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let from = hex_encode(&vk);
        let mut env = Envelope::signed(&sk, EnvelopeKind::FriendRequest, &from, "bob", "w1", None, 10)
            .map_err(|err| TestCaseError::fail(format!("Envelope::signed failed: {err}")))?;
        env.at = env.at.wrapping_add(1);
        let payload = serde_json::to_vec(&env)
            .map_err(|err| TestCaseError::fail(format!("to_vec failed: {err}")))?;

        let carrier = make_carrier(FRIEND_ENVELOPE_DOMAIN, "tenant-r169", vk, &payload)?;
        let ctx = make_context(&from, "tenant-r169")?;
        let res = admission.admit(make_op_id("op-r169-badsig")?, &carrier, &ctx, |_| Ok(()));
        prop_assert!(matches!(
            res,
            Err(LifecycleRejection::Gate(AdmissionRejection::BadSignature))
        ));
    }
}

#[test]
fn friend_envelope_domain_constant_matches_spec() {
    assert_eq!(FRIEND_ENVELOPE_DOMAIN, "id/friend-envelope");
}
