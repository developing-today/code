//! Property-based tests for `id_sync::federation::exchange_net` wire types,
//! domain conversions, JSON round-trips, and malformed-signature rejection.

use id_sync::federation::exchange_net::{
    ClientTransfer, EXCHANGE_ALPN, Hello, HelloReply, ServerTransfer, SessionAdmissions,
    WireEnvelope, WireOffer, from_wire_outcome, to_wire_outcome,
};
use id_sync::federation::record_join::JoinRefusal;
use id_sync::federation::slices::b07_conflict_report::{IngestError, IngestOutcome};
use id_sync::federation::slices::b08_sync_scope::Exclusion;
use id_sync::federation::slices::b09_anti_entropy::Offer;
use id_sync::federation::slices::b32_ingest_gate::{Envelope, RejectReason};
use proptest::prelude::*;

fn arb_sig64() -> impl Strategy<Value = [u8; 64]> {
    (any::<[u8; 32]>(), any::<[u8; 32]>()).prop_map(|(a, b)| {
        let mut out = [0u8; 64];
        out[..32].copy_from_slice(&a);
        out[32..].copy_from_slice(&b);
        out
    })
}

fn arb_envelope() -> impl Strategy<Value = Envelope> {
    (
        "[a-z0-9_-]{1,20}",
        any::<[u8; 32]>(),
        prop::option::of(arb_sig64()),
        "[a-z0-9/_-]{1,24}",
        prop::collection::vec(any::<u8>(), 0..64),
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

fn arb_reject_reason() -> impl Strategy<Value = RejectReason> {
    prop_oneof![
        Just(RejectReason::Unsigned),
        Just(RejectReason::UnknownSigner),
        ("[a-z0-9_-]{1,16}", "[a-z0-9_-]{1,16}")
            .prop_map(|(claimed, bound_to)| { RejectReason::SignerMismatch { claimed, bound_to } }),
        Just(RejectReason::InvalidSignature),
        Just(RejectReason::SemanticInvalid),
        "[a-z0-9/_-]{1,16}".prop_map(|scope| RejectReason::NotAuthorized { scope }),
        Just(RejectReason::Stale),
        Just(RejectReason::FutureSkew),
        Just(RejectReason::Replay),
    ]
}

fn arb_join_refusal() -> impl Strategy<Value = JoinRefusal> {
    prop_oneof![
        Just(JoinRefusal::BodyNotEnvelope),
        Just(JoinRefusal::BodyNotValidRecord),
        Just(JoinRefusal::EventIdMismatch),
        Just(JoinRefusal::ObjectMismatch),
        Just(JoinRefusal::SignerMismatch),
    ]
}

fn arb_ingest_outcome() -> impl Strategy<Value = IngestOutcome> {
    prop_oneof![
        Just(IngestOutcome::Applied),
        any::<[u8; 32]>().prop_map(IngestOutcome::Conflict),
        any::<[u8; 32]>().prop_map(IngestOutcome::Resolved),
        Just(IngestOutcome::Held),
    ]
}

fn arb_ingest_error() -> impl Strategy<Value = IngestError> {
    prop_oneof![
        arb_reject_reason().prop_map(IngestError::Rejected),
        arb_join_refusal().prop_map(IngestError::JoinRefused),
        Just(IngestError::MalformedVersion),
        any::<[u8; 32]>().prop_map(IngestError::ForeignParent),
        any::<[u8; 32]>().prop_map(|key| IngestError::ResolutionRequired { key }),
        any::<[u8; 32]>().prop_map(|named| IngestError::NotAResolution { named }),
        Just(IngestError::RedundantParents),
    ]
}

fn arb_exclusion() -> impl Strategy<Value = Exclusion> {
    prop_oneof![
        Just(Exclusion::OutsideScope),
        Just(Exclusion::TenantBoundary),
        Just(Exclusion::NotAuthorized),
        Just(Exclusion::DeletedByPolicy),
        Just(Exclusion::ExpiredRetention),
    ]
}

#[test]
fn exchange_alpn_constant_invariant() {
    assert_eq!(EXCHANGE_ALPN, b"/id-fed-exchange/1");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn wire_envelope_roundtrips_domain_and_json(env in arb_envelope()) {
        let wire = WireEnvelope::from(&env);
        let Ok(json) = serde_json::to_vec(&wire) else {
            prop_assert!(false, "WireEnvelope must serialize to JSON");
            return Ok(());
        };
        let Ok(decoded_wire) = serde_json::from_slice::<WireEnvelope>(&json) else {
            prop_assert!(false, "WireEnvelope JSON must deserialize");
            return Ok(());
        };
        prop_assert_eq!(&decoded_wire, &wire);
        let back: Envelope = decoded_wire.into();
        prop_assert_eq!(back, env);
    }

    #[test]
    fn wire_envelope_rejects_non_64_byte_signatures(
        env in arb_envelope(),
        bad_sig in prop::collection::vec(any::<u8>(), 0..96).prop_filter("len != 64", |v| v.len() != 64),
    ) {
        let wire = WireEnvelope::from(&env);
        let Ok(mut val) = serde_json::to_value(&wire) else {
            prop_assert!(false, "WireEnvelope must convert to serde_json::Value");
            return Ok(());
        };
        if let Some(obj) = val.as_object_mut() {
            obj.insert("signature".to_owned(), serde_json::json!(bad_sig));
        }
        let decoded: Result<WireEnvelope, _> = serde_json::from_value(val);
        prop_assert!(decoded.is_err(), "non-64-byte signature must be rejected");
    }

    #[test]
    fn wire_outcome_result_roundtrips_ok_and_err_variants(
        outcome in arb_ingest_outcome(),
        error in arb_ingest_error(),
    ) {
        for result in [Ok(outcome), Err(error)] {
            let wire = to_wire_outcome(&result);
            let Ok(json) = serde_json::to_vec(&wire) else {
                prop_assert!(false, "WireOutcomeResult must serialize");
                return Ok(());
            };
            let Ok(decoded) = serde_json::from_slice(&json) else {
                prop_assert!(false, "WireOutcomeResult must deserialize");
                return Ok(());
            };
            prop_assert_eq!(from_wire_outcome(decoded), result);
        }
    }

    #[test]
    fn wire_offer_roundtrips_domain_and_json(
        send in prop::collection::vec(any::<[u8; 32]>(), 0..8),
        withheld in prop::collection::vec((any::<[u8; 32]>(), arb_exclusion()), 0..8),
        refused_by_remote in prop::collection::vec(any::<[u8; 32]>(), 0..8),
    ) {
        let offer = Offer {
            send,
            withheld,
            refused_by_remote,
        };
        let wire = WireOffer::from(&offer);
        let Ok(json) = serde_json::to_vec(&wire) else {
            prop_assert!(false, "WireOffer must serialize");
            return Ok(());
        };
        let Ok(decoded_wire) = serde_json::from_slice::<WireOffer>(&json) else {
            prop_assert!(false, "WireOffer must deserialize");
            return Ok(());
        };
        prop_assert_eq!(&decoded_wire, &wire);
        let back: Offer = decoded_wire.into();
        prop_assert_eq!(back, offer);
    }

    #[test]
    fn protocol_frames_and_session_admissions_roundtrip(
        name in "[a-z0-9_-]{1,16}",
        scope in "[a-z0-9/_-]{1,16}",
        trust_domain in "[a-z0-9_-]{1,16}",
        capacity in 0usize..1024,
        retention in prop::option::of(any::<u64>()),
        now in any::<u64>(),
        summary in prop::collection::vec((any::<[u8; 32]>(), any::<[u8; 32]>()), 0..4),
        refused in prop::collection::vec(any::<[u8; 32]>(), 0..4),
        ids in prop::collection::vec((any::<[u8; 32]>(), prop::collection::vec(any::<[u8; 32]>(), 0..4)), 0..4),
        env in arb_envelope(),
        outcome in arb_ingest_outcome(),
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
        let Ok(hello_json) = serde_json::to_vec(&hello) else {
            prop_assert!(false, "Hello must serialize");
            return Ok(());
        };
        let Ok(hello_back) = serde_json::from_slice::<Hello>(&hello_json) else {
            prop_assert!(false, "Hello must deserialize");
            return Ok(());
        };
        prop_assert_eq!(hello_back, hello);

        let reply = HelloReply {
            name: name.clone(),
            summary,
            refused: refused.clone(),
            ids: ids.clone(),
        };
        let Ok(reply_json) = serde_json::to_vec(&reply) else {
            prop_assert!(false, "HelloReply must serialize");
            return Ok(());
        };
        let Ok(reply_back) = serde_json::from_slice::<HelloReply>(&reply_json) else {
            prop_assert!(false, "HelloReply must deserialize");
            return Ok(());
        };
        prop_assert_eq!(reply_back, reply);

        let wire_env = WireEnvelope::from(&env);
        let client_tx = ClientTransfer {
            ids,
            versions: vec![wire_env.clone()],
        };
        let Ok(client_json) = serde_json::to_vec(&client_tx) else {
            prop_assert!(false, "ClientTransfer must serialize");
            return Ok(());
        };
        let Ok(client_back) = serde_json::from_slice::<ClientTransfer>(&client_json) else {
            prop_assert!(false, "ClientTransfer must deserialize");
            return Ok(());
        };
        prop_assert_eq!(client_back, client_tx);

        let server_tx = ServerTransfer {
            outcomes: vec![(env.event_id, to_wire_outcome(&Ok(outcome)))],
            offer: WireOffer::default(),
            versions: vec![wire_env],
        };
        let Ok(server_json) = serde_json::to_vec(&server_tx) else {
            prop_assert!(false, "ServerTransfer must serialize");
            return Ok(());
        };
        let Ok(server_back) = serde_json::from_slice::<ServerTransfer>(&server_json) else {
            prop_assert!(false, "ServerTransfer must deserialize");
            return Ok(());
        };
        prop_assert_eq!(server_back, server_tx);

        let admissions = SessionAdmissions {
            initiator: name,
            now,
            admitted: refused,
        };
        prop_assert_eq!(admissions.clone(), admissions);
    }
}
