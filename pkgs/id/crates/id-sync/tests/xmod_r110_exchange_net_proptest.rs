//! Property-based tests for [`id_sync::federation::exchange_net`].
//!
//! Covers wire-to-domain bijections (`WireEnvelope`, `WireOutcome`, `WireError`,
//! `WireRejectReason`, `WireJoinRefusal`, `WireExclusion`, `WireOffer`), JSON
//! round-trip fidelity, `#[serde(deny_unknown_fields)]` enforcement, and 64-byte
//! signature length validation (`de_signature`).

use id_sync::federation::exchange_net::{
    ClientTransfer, EXCHANGE_ALPN, Hello, HelloReply, ServerTransfer, WireEnvelope, WireError,
    WireExclusion, WireJoinRefusal, WireOffer, WireOutcome, WireOutcomeResult, WireRejectReason,
    from_wire_outcome, to_wire_outcome,
};
use id_sync::federation::record_join::JoinRefusal;
use id_sync::federation::slices::b07_conflict_report::{IngestError, IngestOutcome};
use id_sync::federation::slices::b08_sync_scope::Exclusion;
use id_sync::federation::slices::b09_anti_entropy::Offer;
use id_sync::federation::slices::b32_ingest_gate::{Envelope, RejectReason};
use proptest::prelude::*;

/// Builds a 32-byte array strategy.
fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

/// Builds an optional 64-byte signature strategy.
fn arb_opt_sig64() -> impl Strategy<Value = Option<[u8; 64]>> {
    prop_oneof![
        Just(None),
        (arb_bytes32(), arb_bytes32()).prop_map(|(a, b)| {
            let mut out = [0u8; 64];
            out[..32].copy_from_slice(&a);
            out[32..].copy_from_slice(&b);
            Some(out)
        }),
    ]
}

/// Builds an arbitrary domain [`Envelope`].
fn arb_envelope() -> impl Strategy<Value = Envelope> {
    (
        "[a-z0-9._-]{0,24}",
        arb_bytes32(),
        arb_opt_sig64(),
        "[a-z0-9:/._-]{0,24}",
        prop::collection::vec(any::<u8>(), 0..64),
        arb_bytes32(),
        arb_bytes32(),
        any::<u64>(),
    )
        .prop_map(
            |(
                signer,
                verifying_key,
                signature,
                scope,
                payload,
                payload_digest,
                event_id,
                issued_at,
            )| Envelope {
                signer,
                verifying_key,
                signature,
                scope,
                payload,
                payload_digest,
                event_id,
                issued_at,
            },
        )
}

/// Builds an arbitrary domain [`RejectReason`].
fn arb_reject_reason() -> impl Strategy<Value = RejectReason> {
    prop_oneof![
        Just(RejectReason::Unsigned),
        Just(RejectReason::UnknownSigner),
        ("[a-z0-9._-]{1,16}", "[a-z0-9._-]{1,16}").prop_map(|(claimed, bound_to)| {
            RejectReason::SignerMismatch { claimed, bound_to }
        }),
        Just(RejectReason::InvalidSignature),
        Just(RejectReason::SemanticInvalid),
        "[a-z0-9:/._-]{1,16}".prop_map(|scope| RejectReason::NotAuthorized { scope }),
        Just(RejectReason::Stale),
        Just(RejectReason::FutureSkew),
        Just(RejectReason::Replay),
    ]
}

/// Builds an arbitrary domain [`JoinRefusal`].
fn arb_join_refusal() -> impl Strategy<Value = JoinRefusal> {
    prop_oneof![
        Just(JoinRefusal::BodyNotEnvelope),
        Just(JoinRefusal::BodyNotValidRecord),
        Just(JoinRefusal::EventIdMismatch),
        Just(JoinRefusal::ObjectMismatch),
        Just(JoinRefusal::SignerMismatch),
    ]
}

/// Builds an arbitrary domain [`IngestOutcome`].
fn arb_ingest_outcome() -> impl Strategy<Value = IngestOutcome> {
    prop_oneof![
        Just(IngestOutcome::Applied),
        arb_bytes32().prop_map(IngestOutcome::Conflict),
        arb_bytes32().prop_map(IngestOutcome::Resolved),
        Just(IngestOutcome::Held),
    ]
}

/// Builds an arbitrary domain [`IngestError`].
fn arb_ingest_error() -> impl Strategy<Value = IngestError> {
    prop_oneof![
        arb_reject_reason().prop_map(IngestError::Rejected),
        arb_join_refusal().prop_map(IngestError::JoinRefused),
        Just(IngestError::MalformedVersion),
        arb_bytes32().prop_map(IngestError::ForeignParent),
        arb_bytes32().prop_map(|key| IngestError::ResolutionRequired { key }),
        arb_bytes32().prop_map(|named| IngestError::NotAResolution { named }),
        Just(IngestError::RedundantParents),
    ]
}

/// Builds an arbitrary domain [`Exclusion`].
fn arb_exclusion() -> impl Strategy<Value = Exclusion> {
    prop_oneof![
        Just(Exclusion::OutsideScope),
        Just(Exclusion::TenantBoundary),
        Just(Exclusion::NotAuthorized),
        Just(Exclusion::DeletedByPolicy),
        Just(Exclusion::ExpiredRetention),
    ]
}

/// Builds an arbitrary domain [`Offer`].
fn arb_offer() -> impl Strategy<Value = Offer> {
    (
        prop::collection::vec(arb_bytes32(), 0..6),
        prop::collection::vec((arb_bytes32(), arb_exclusion()), 0..6),
        prop::collection::vec(arb_bytes32(), 0..6),
    )
        .prop_map(|(send, withheld, refused_by_remote)| Offer {
            send,
            withheld,
            refused_by_remote,
        })
}

/// Inserts an unknown JSON field into an object value and asserts deserialization fails.
fn assert_rejects_unknown_field<T>(value: &T) -> Result<(), TestCaseError>
where
    T: serde::Serialize + serde::de::DeserializeOwned + std::fmt::Debug,
{
    let Ok(mut json_val) = serde_json::to_value(value) else {
        return Err(TestCaseError::fail("failed to serialize value to JSON"));
    };
    let Some(obj) = json_val.as_object_mut() else {
        return Err(TestCaseError::fail("expected JSON object representation"));
    };
    obj.insert(
        String::from("__r110_unknown_field"),
        serde_json::Value::Bool(true),
    );
    let parsed = serde_json::from_value::<T>(json_val);
    prop_assert!(parsed.is_err(), "expected deny_unknown_fields rejection");
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn wire_envelope_conversion_and_json_roundtrip_and_sig_len_rejection(
        envelope in arb_envelope(),
        bad_sig in prop::collection::vec(any::<u8>(), 0..96).prop_filter(
            "signature length must not be 64",
            |bytes| bytes.len() != 64,
        ),
    ) {
        let wire = WireEnvelope::from(&envelope);
        let back = Envelope::from(wire.clone());
        prop_assert_eq!(&back, &envelope);

        let Ok(encoded) = serde_json::to_string(&wire) else {
            return Err(TestCaseError::fail("WireEnvelope JSON encode failed"));
        };
        let Ok(decoded) = serde_json::from_str::<WireEnvelope>(&encoded) else {
            return Err(TestCaseError::fail("WireEnvelope JSON decode failed"));
        };
        prop_assert_eq!(&decoded, &wire);
        assert_rejects_unknown_field(&wire)?;

        let Ok(mut json_val) = serde_json::to_value(&wire) else {
            return Err(TestCaseError::fail("WireEnvelope to_value failed"));
        };
        if let Some(obj) = json_val.as_object_mut() {
            obj.insert(
                String::from("signature"),
                serde_json::Value::Array(
                    bad_sig.into_iter().map(serde_json::Value::from).collect(),
                ),
            );
        }
        let bad_parse = serde_json::from_value::<WireEnvelope>(json_val);
        prop_assert!(bad_parse.is_err(), "non-64-byte signature must fail decode");
    }

    #[test]
    fn wire_outcome_error_and_offer_bijection_and_json_roundtrip(
        outcome in arb_ingest_outcome(),
        error in arb_ingest_error(),
        offer in arb_offer(),
    ) {
        let ok_res: Result<IngestOutcome, IngestError> = Ok(outcome);
        let wire_ok: WireOutcomeResult = to_wire_outcome(&ok_res);
        prop_assert_eq!(from_wire_outcome(wire_ok.clone()), ok_res);

        let Ok(ok_json) = serde_json::to_string(&wire_ok) else {
            return Err(TestCaseError::fail("WireOutcomeResult Ok JSON encode failed"));
        };
        let Ok(ok_back) = serde_json::from_str::<WireOutcomeResult>(&ok_json) else {
            return Err(TestCaseError::fail("WireOutcomeResult Ok JSON decode failed"));
        };
        prop_assert_eq!(ok_back, wire_ok);

        let err_res: Result<IngestOutcome, IngestError> = Err(error);
        let wire_err: WireOutcomeResult = to_wire_outcome(&err_res);
        prop_assert_eq!(from_wire_outcome(wire_err.clone()), err_res);

        let Ok(err_json) = serde_json::to_string(&wire_err) else {
            return Err(TestCaseError::fail("WireOutcomeResult Err JSON encode failed"));
        };
        let Ok(err_back) = serde_json::from_str::<WireOutcomeResult>(&err_json) else {
            return Err(TestCaseError::fail("WireOutcomeResult Err JSON decode failed"));
        };
        prop_assert_eq!(err_back, wire_err);

        let wire_offer = WireOffer::from(&offer);
        prop_assert_eq!(Offer::from(wire_offer.clone()), offer);
        let Ok(offer_json) = serde_json::to_string(&wire_offer) else {
            return Err(TestCaseError::fail("WireOffer JSON encode failed"));
        };
        let Ok(offer_back) = serde_json::from_str::<WireOffer>(&offer_json) else {
            return Err(TestCaseError::fail("WireOffer JSON decode failed"));
        };
        prop_assert_eq!(&offer_back, &wire_offer);
        assert_rejects_unknown_field(&wire_offer)?;

        // Exercise direct WireOutcome/WireError/WireRejectReason/WireJoinRefusal/WireExclusion round-trips.
        let sample_wire_outcome = WireOutcome::from(&IngestOutcome::Applied);
        prop_assert_eq!(IngestOutcome::from(sample_wire_outcome), IngestOutcome::Applied);
        let sample_wire_err = WireError::Rejected(WireRejectReason::Unsigned);
        prop_assert_eq!(
            IngestError::from(sample_wire_err),
            IngestError::Rejected(RejectReason::Unsigned)
        );
        let sample_join = WireJoinRefusal::from(&JoinRefusal::SignerMismatch);
        prop_assert_eq!(JoinRefusal::from(sample_join), JoinRefusal::SignerMismatch);
        let sample_excl = WireExclusion::from(&Exclusion::ExpiredRetention);
        prop_assert_eq!(Exclusion::from(sample_excl), Exclusion::ExpiredRetention);
    }

    #[test]
    fn exchange_frames_json_roundtrip_and_deny_unknown_fields(
        name in "[a-z0-9._-]{1,16}",
        scope in "[a-z0-9:/._-]{1,16}",
        trust_domain in "[a-z0-9._-]{1,16}",
        capacity in 0usize..1024usize,
        retention in prop::option::of(any::<u64>()),
        now in any::<u64>(),
        summary in prop::collection::vec((arb_bytes32(), arb_bytes32()), 0..4),
        refused in prop::collection::vec(arb_bytes32(), 0..4),
        ids in prop::collection::vec((arb_bytes32(), prop::collection::vec(arb_bytes32(), 0..3)), 0..3),
        env in arb_envelope(),
        outcome in arb_ingest_outcome(),
        offer in arb_offer(),
        event_id in arb_bytes32(),
    ) {
        prop_assert_eq!(EXCHANGE_ALPN, b"/id-fed-exchange/1");

        let hello = Hello {
            name: name.clone(),
            scope,
            trust_domain,
            capacity,
            retention,
            now,
            summary: summary.clone(),
            refused: refused.clone(),
        };
        let Ok(hello_json) = serde_json::to_string(&hello) else {
            return Err(TestCaseError::fail("Hello JSON encode failed"));
        };
        let Ok(hello_back) = serde_json::from_str::<Hello>(&hello_json) else {
            return Err(TestCaseError::fail("Hello JSON decode failed"));
        };
        prop_assert_eq!(&hello_back, &hello);
        assert_rejects_unknown_field(&hello)?;

        let reply = HelloReply {
            name,
            summary,
            refused,
            ids: ids.clone(),
        };
        let Ok(reply_json) = serde_json::to_string(&reply) else {
            return Err(TestCaseError::fail("HelloReply JSON encode failed"));
        };
        let Ok(reply_back) = serde_json::from_str::<HelloReply>(&reply_json) else {
            return Err(TestCaseError::fail("HelloReply JSON decode failed"));
        };
        prop_assert_eq!(&reply_back, &reply);
        assert_rejects_unknown_field(&reply)?;

        let wire_env = WireEnvelope::from(&env);
        let client_tx = ClientTransfer {
            ids,
            versions: vec![wire_env.clone()],
        };
        let Ok(ct_json) = serde_json::to_string(&client_tx) else {
            return Err(TestCaseError::fail("ClientTransfer JSON encode failed"));
        };
        let Ok(ct_back) = serde_json::from_str::<ClientTransfer>(&ct_json) else {
            return Err(TestCaseError::fail("ClientTransfer JSON decode failed"));
        };
        prop_assert_eq!(&ct_back, &client_tx);
        assert_rejects_unknown_field(&client_tx)?;

        let server_tx = ServerTransfer {
            outcomes: vec![(event_id, to_wire_outcome(&Ok(outcome)))],
            offer: WireOffer::from(&offer),
            versions: vec![wire_env],
        };
        let Ok(st_json) = serde_json::to_string(&server_tx) else {
            return Err(TestCaseError::fail("ServerTransfer JSON encode failed"));
        };
        let Ok(st_back) = serde_json::from_str::<ServerTransfer>(&st_json) else {
            return Err(TestCaseError::fail("ServerTransfer JSON decode failed"));
        };
        prop_assert_eq!(&st_back, &server_tx);
        assert_rejects_unknown_field(&server_tx)?;
    }
}
