//! Property-based tests for `id_sync::federation::exchange_net`
//! (wire/domain conversion bijections, custom 64-byte signature codec,
//! `EXCHANGE_ALPN`, and strict `deny_unknown_fields` JSON frame round-trips).
//!
//! Producer batch `id-sync-xmod-002549-exchange-net-proptest-v1` (Refs #12232).

#![forbid(unsafe_code)]

use id_sync::federation::exchange_net::{
    ClientTransfer, EXCHANGE_ALPN, Hello, HelloReply, ServerTransfer, WireEnvelope, WireError,
    WireExclusion, WireJoinRefusal, WireOffer, WireOutcome, WireRejectReason, from_wire_outcome,
    to_wire_outcome,
};
use id_sync::federation::record_join::JoinRefusal;
use id_sync::federation::slices::b07_conflict_report::{IngestError, IngestOutcome};
use id_sync::federation::slices::b08_sync_scope::Exclusion;
use id_sync::federation::slices::b09_anti_entropy::Offer;
use id_sync::federation::slices::b32_ingest_gate::{Envelope, RejectReason};
use proptest::prelude::*;

fn short_str() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._:/-]{0,24}"
}

fn sig64_strategy() -> impl Strategy<Value = Option<[u8; 64]>> {
    prop_oneof![
        Just(None),
        (any::<[u8; 32]>(), any::<[u8; 32]>()).prop_map(|(lo, hi)| {
            let mut out = [0_u8; 64];
            out[..32].copy_from_slice(&lo);
            out[32..].copy_from_slice(&hi);
            Some(out)
        }),
    ]
}

fn envelope_strategy() -> impl Strategy<Value = Envelope> {
    (
        short_str(),
        any::<[u8; 32]>(),
        sig64_strategy(),
        short_str(),
        prop::collection::vec(any::<u8>(), 0..=48),
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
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
            )| {
                Envelope {
                    signer,
                    verifying_key,
                    signature,
                    scope,
                    payload,
                    payload_digest,
                    event_id,
                    issued_at,
                }
            },
        )
}

fn reject_reason_strategy() -> impl Strategy<Value = RejectReason> {
    prop_oneof![
        Just(RejectReason::Unsigned),
        Just(RejectReason::UnknownSigner),
        (short_str(), short_str())
            .prop_map(|(claimed, bound_to)| { RejectReason::SignerMismatch { claimed, bound_to } }),
        Just(RejectReason::InvalidSignature),
        Just(RejectReason::SemanticInvalid),
        short_str().prop_map(|scope| RejectReason::NotAuthorized { scope }),
        Just(RejectReason::Stale),
        Just(RejectReason::FutureSkew),
        Just(RejectReason::Replay),
    ]
}

fn join_refusal_strategy() -> impl Strategy<Value = JoinRefusal> {
    prop_oneof![
        Just(JoinRefusal::BodyNotEnvelope),
        Just(JoinRefusal::BodyNotValidRecord),
        Just(JoinRefusal::EventIdMismatch),
        Just(JoinRefusal::ObjectMismatch),
        Just(JoinRefusal::SignerMismatch),
    ]
}

fn ingest_outcome_strategy() -> impl Strategy<Value = IngestOutcome> {
    prop_oneof![
        Just(IngestOutcome::Applied),
        any::<[u8; 32]>().prop_map(IngestOutcome::Conflict),
        any::<[u8; 32]>().prop_map(IngestOutcome::Resolved),
        Just(IngestOutcome::Held),
    ]
}

fn ingest_error_strategy() -> impl Strategy<Value = IngestError> {
    prop_oneof![
        reject_reason_strategy().prop_map(IngestError::Rejected),
        join_refusal_strategy().prop_map(IngestError::JoinRefused),
        Just(IngestError::MalformedVersion),
        any::<[u8; 32]>().prop_map(IngestError::ForeignParent),
        any::<[u8; 32]>().prop_map(|key| IngestError::ResolutionRequired { key }),
        any::<[u8; 32]>().prop_map(|named| IngestError::NotAResolution { named }),
        Just(IngestError::RedundantParents),
    ]
}

fn exclusion_strategy() -> impl Strategy<Value = Exclusion> {
    prop_oneof![
        Just(Exclusion::OutsideScope),
        Just(Exclusion::TenantBoundary),
        Just(Exclusion::NotAuthorized),
        Just(Exclusion::DeletedByPolicy),
        Just(Exclusion::ExpiredRetention),
    ]
}

fn offer_strategy() -> impl Strategy<Value = Offer> {
    (
        prop::collection::vec(any::<[u8; 32]>(), 0..=8),
        prop::collection::vec((any::<[u8; 32]>(), exclusion_strategy()), 0..=8),
        prop::collection::vec(any::<[u8; 32]>(), 0..=8),
    )
        .prop_map(|(send, withheld, refused_by_remote)| Offer {
            send,
            withheld,
            refused_by_remote,
        })
}

#[test]
fn exchange_alpn_is_version_1_wire_identifier() {
    assert_eq!(EXCHANGE_ALPN, b"/id-fed-exchange/1");
    assert!(EXCHANGE_ALPN.is_ascii());
}

proptest! {
    #[test]
    fn prop_wire_envelope_bijection_and_json_round_trip(env in envelope_strategy()) {
        let wire = WireEnvelope::from(&env);
        let back = Envelope::from(wire.clone());
        prop_assert_eq!(&back, &env);

        let json = serde_json::to_vec(&wire)
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;
        let decoded: WireEnvelope = serde_json::from_slice(&json)
            .map_err(|err| TestCaseError::fail(format!("decode failed: {err}")))?;
        prop_assert_eq!(&decoded, &wire);
        prop_assert_eq!(Envelope::from(decoded), env);
    }

    #[test]
    fn prop_wire_envelope_rejects_non_64_byte_signatures(
        env in envelope_strategy(),
        bad_sig in prop::collection::vec(any::<u8>(), 0..=96)
            .prop_filter("must not be 64 bytes", |v| v.len() != 64),
    ) {
        let wire = WireEnvelope::from(&env);
        let mut val = serde_json::to_value(&wire)
            .map_err(|err| TestCaseError::fail(format!("to_value failed: {err}")))?;
        let Some(obj) = val.as_object_mut() else {
            return Err(TestCaseError::fail("WireEnvelope must serialize as JSON object"));
        };
        obj.insert("signature".to_owned(), serde_json::json!(bad_sig));
        let res = serde_json::from_value::<WireEnvelope>(val);
        prop_assert!(res.is_err());
    }

    #[test]
    fn prop_wire_outcome_error_and_result_bijections_round_trip(
        outcome in ingest_outcome_strategy(),
        error in ingest_error_strategy(),
    ) {
        let wire_ok = WireOutcome::from(&outcome);
        prop_assert_eq!(IngestOutcome::from(wire_ok), outcome);

        let wire_err = WireError::from(&error);
        prop_assert_eq!(IngestError::from(wire_err), error.clone());

        let ok_res: Result<IngestOutcome, IngestError> = Ok(outcome);
        let wire_ok_res = to_wire_outcome(&ok_res);
        let ok_json = serde_json::to_vec(&wire_ok_res)
            .map_err(|err| TestCaseError::fail(format!("encode ok failed: {err}")))?;
        let ok_dec: Result<WireOutcome, WireError> = serde_json::from_slice(&ok_json)
            .map_err(|err| TestCaseError::fail(format!("decode ok failed: {err}")))?;
        prop_assert_eq!(from_wire_outcome(ok_dec), ok_res);

        let err_res: Result<IngestOutcome, IngestError> = Err(error);
        let wire_err_res = to_wire_outcome(&err_res);
        let err_json = serde_json::to_vec(&wire_err_res)
            .map_err(|err| TestCaseError::fail(format!("encode err failed: {err}")))?;
        let err_dec: Result<WireOutcome, WireError> = serde_json::from_slice(&err_json)
            .map_err(|err| TestCaseError::fail(format!("decode err failed: {err}")))?;
        prop_assert_eq!(from_wire_outcome(err_dec), err_res);
    }

    #[test]
    fn prop_wire_reject_reason_join_refusal_exclusion_and_offer_bijections(
        reason in reject_reason_strategy(),
        refusal in join_refusal_strategy(),
        exclusion in exclusion_strategy(),
        offer in offer_strategy(),
    ) {
        let wire_reason = WireRejectReason::from(&reason);
        prop_assert_eq!(RejectReason::from(wire_reason), reason);

        let wire_refusal = WireJoinRefusal::from(&refusal);
        prop_assert_eq!(JoinRefusal::from(wire_refusal), refusal);

        let wire_excl = WireExclusion::from(&exclusion);
        prop_assert_eq!(Exclusion::from(wire_excl), exclusion);

        let wire_offer = WireOffer::from(&offer);
        let json = serde_json::to_vec(&wire_offer)
            .map_err(|err| TestCaseError::fail(format!("encode offer failed: {err}")))?;
        let dec: WireOffer = serde_json::from_slice(&json)
            .map_err(|err| TestCaseError::fail(format!("decode offer failed: {err}")))?;
        prop_assert_eq!(&dec, &wire_offer);
        prop_assert_eq!(Offer::from(dec), offer);
    }

    #[test]
    fn prop_exchange_protocol_frames_round_trip_and_reject_unknown_fields(
        name in short_str(),
        scope in short_str(),
        trust_domain in short_str(),
        capacity in 0_usize..10_000_usize,
        retention in prop::option::of(any::<u64>()),
        now in any::<u64>(),
        summary in prop::collection::vec((any::<[u8; 32]>(), any::<[u8; 32]>()), 0..=4),
        refused in prop::collection::vec(any::<[u8; 32]>(), 0..=4),
        ids in prop::collection::vec(
            (any::<[u8; 32]>(), prop::collection::vec(any::<[u8; 32]>(), 0..=4)),
            0..=3,
        ),
        env in envelope_strategy(),
        offer in offer_strategy(),
        outcome in ingest_outcome_strategy(),
    ) {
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
        let hello_json = serde_json::to_vec(&hello)
            .map_err(|err| TestCaseError::fail(format!("hello encode failed: {err}")))?;
        let hello_rt: Hello = serde_json::from_slice(&hello_json)
            .map_err(|err| TestCaseError::fail(format!("hello decode failed: {err}")))?;
        prop_assert_eq!(&hello_rt, &hello);

        let reply = HelloReply {
            name,
            summary,
            refused,
            ids: ids.clone(),
        };
        let reply_json = serde_json::to_vec(&reply)
            .map_err(|err| TestCaseError::fail(format!("reply encode failed: {err}")))?;
        let reply_rt: HelloReply = serde_json::from_slice(&reply_json)
            .map_err(|err| TestCaseError::fail(format!("reply decode failed: {err}")))?;
        prop_assert_eq!(&reply_rt, &reply);

        let wire_env = WireEnvelope::from(&env);
        let client_tx = ClientTransfer {
            ids,
            versions: vec![wire_env.clone()],
        };
        let client_json = serde_json::to_vec(&client_tx)
            .map_err(|err| TestCaseError::fail(format!("client_tx encode failed: {err}")))?;
        let client_rt: ClientTransfer = serde_json::from_slice(&client_json)
            .map_err(|err| TestCaseError::fail(format!("client_tx decode failed: {err}")))?;
        prop_assert_eq!(&client_rt, &client_tx);

        let server_tx = ServerTransfer {
            outcomes: vec![(env.event_id, Ok(WireOutcome::from(&outcome)))],
            offer: WireOffer::from(&offer),
            versions: vec![wire_env],
        };
        let server_json = serde_json::to_vec(&server_tx)
            .map_err(|err| TestCaseError::fail(format!("server_tx encode failed: {err}")))?;
        let server_rt: ServerTransfer = serde_json::from_slice(&server_json)
            .map_err(|err| TestCaseError::fail(format!("server_tx decode failed: {err}")))?;
        prop_assert_eq!(&server_rt, &server_tx);

        let mut mutated = serde_json::to_value(&server_tx)
            .map_err(|err| TestCaseError::fail(format!("to_value failed: {err}")))?;
        let Some(obj) = mutated.as_object_mut() else {
            return Err(TestCaseError::fail("ServerTransfer must serialize as JSON object"));
        };
        obj.insert("unexpected_extra".to_owned(), serde_json::json!(1));
        prop_assert!(serde_json::from_value::<ServerTransfer>(mutated).is_err());
    }
}
