//! Property-based tests for `id_sync::federation::exchange_net` wire codecs (Refs #12232).
//!
//! Covers lossless bidirectional conversions and JSON roundtrips for
//! `WireEnvelope`, `WireOutcome`, `WireRejectReason`, `WireJoinRefusal`,
//! `WireError`, `WireExclusion`, `WireOffer`, `Hello`, `HelloReply`,
//! `ClientTransfer`, and `ServerTransfer`, plus signature-length validation
//! and `deny_unknown_fields` enforcement.

use id_sync::federation::exchange_net::{
    ClientTransfer, EXCHANGE_ALPN, Hello, HelloReply, ServerTransfer, WireEnvelope, WireError,
    WireExclusion, WireJoinRefusal, WireOffer, WireOutcome, WireRejectReason, from_wire_outcome,
    to_wire_outcome,
};
use id_sync::federation::record_join::JoinRefusal;
use id_sync::federation::slices::b07_conflict_report::{IngestError, IngestOutcome};
use id_sync::federation::slices::b08_sync_scope::Exclusion;
use id_sync::federation::slices::b09_anti_entropy::Offer;
use id_sync::federation::slices::b32_ingest_gate::{Envelope, EventId, RejectReason};
use proptest::prelude::*;

fn arb_str() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,12}"
}

fn arb_sig_opt() -> impl Strategy<Value = Option<[u8; 64]>> {
    prop::option::of(prop::collection::vec(any::<u8>(), 64..=64).prop_map(|v| {
        let mut arr = [0u8; 64];
        arr.copy_from_slice(&v);
        arr
    }))
}

fn arb_envelope() -> impl Strategy<Value = Envelope> {
    (
        arb_str(),
        any::<[u8; 32]>(),
        arb_sig_opt(),
        arb_str(),
        prop::collection::vec(any::<u8>(), 0..48),
        any::<[u8; 32]>(),
        any::<EventId>(),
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

fn arb_outcome() -> impl Strategy<Value = IngestOutcome> {
    prop_oneof![
        Just(IngestOutcome::Applied),
        any::<[u8; 32]>().prop_map(IngestOutcome::Conflict),
        any::<[u8; 32]>().prop_map(IngestOutcome::Resolved),
        Just(IngestOutcome::Held),
    ]
}

fn arb_reject_reason() -> impl Strategy<Value = RejectReason> {
    prop_oneof![
        Just(RejectReason::Unsigned),
        Just(RejectReason::UnknownSigner),
        (arb_str(), arb_str())
            .prop_map(|(claimed, bound_to)| RejectReason::SignerMismatch { claimed, bound_to }),
        Just(RejectReason::InvalidSignature),
        Just(RejectReason::SemanticInvalid),
        arb_str().prop_map(|scope| RejectReason::NotAuthorized { scope }),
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

fn arb_ingest_error() -> impl Strategy<Value = IngestError> {
    prop_oneof![
        arb_reject_reason().prop_map(IngestError::Rejected),
        arb_join_refusal().prop_map(IngestError::JoinRefused),
        Just(IngestError::MalformedVersion),
        any::<EventId>().prop_map(IngestError::ForeignParent),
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

proptest! {
    #[test]
    fn prop_wire_envelope_roundtrip_and_json(env in arb_envelope()) {
        let wire = WireEnvelope::from(&env);
        let Ok(json) = serde_json::to_string(&wire) else {
            prop_assert!(false, "WireEnvelope failed to serialize");
            return Ok(());
        };
        let Ok(decoded_wire) = serde_json::from_str::<WireEnvelope>(&json) else {
            prop_assert!(false, "WireEnvelope failed to deserialize");
            return Ok(());
        };
        prop_assert_eq!(&decoded_wire, &wire);
        let back: Envelope = decoded_wire.into();
        prop_assert_eq!(back, env);
    }

    #[test]
    fn prop_wire_envelope_rejects_bad_sig_len_and_unknown_field(
        env in arb_envelope(),
        bad_len in prop_oneof![0usize..64usize, 65usize..80usize],
    ) {
        let wire = WireEnvelope::from(&env);
        let Ok(mut val) = serde_json::to_value(&wire) else {
            prop_assert!(false, "to_value failed");
            return Ok(());
        };
        let mut bad_sig_val = val.clone();
        if let Some(map) = bad_sig_val.as_object_mut() {
            map.insert(String::from("signature"), serde_json::json!(vec![0u8; bad_len]));
        }
        prop_assert!(serde_json::from_value::<WireEnvelope>(bad_sig_val).is_err());

        if let Some(map) = val.as_object_mut() {
            map.insert(String::from("extra_unknown"), serde_json::json!(1));
        }
        prop_assert!(serde_json::from_value::<WireEnvelope>(val).is_err());
    }

    #[test]
    fn prop_wire_outcome_and_result_roundtrip(
        outcome in arb_outcome(),
        error in arb_ingest_error(),
    ) {
        let wire_o = WireOutcome::from(&outcome);
        let Ok(json_o) = serde_json::to_string(&wire_o) else {
            prop_assert!(false, "WireOutcome serialize failed");
            return Ok(());
        };
        let Ok(back_o) = serde_json::from_str::<WireOutcome>(&json_o) else {
            prop_assert!(false, "WireOutcome deserialize failed");
            return Ok(());
        };
        prop_assert_eq!(IngestOutcome::from(back_o), outcome);

        let ok_res: Result<IngestOutcome, IngestError> = Ok(outcome);
        prop_assert_eq!(from_wire_outcome(to_wire_outcome(&ok_res)), ok_res);

        let err_res: Result<IngestOutcome, IngestError> = Err(error);
        prop_assert_eq!(from_wire_outcome(to_wire_outcome(&err_res)), err_res);
    }

    #[test]
    fn prop_wire_reject_reason_join_refusal_and_error_roundtrip(
        reason in arb_reject_reason(),
        refusal in arb_join_refusal(),
        err in arb_ingest_error(),
    ) {
        let wr = WireRejectReason::from(&reason);
        let Ok(j1) = serde_json::to_string(&wr) else {
            prop_assert!(false, "WireRejectReason serialize failed");
            return Ok(());
        };
        let Ok(d1) = serde_json::from_str::<WireRejectReason>(&j1) else {
            prop_assert!(false, "WireRejectReason deserialize failed");
            return Ok(());
        };
        prop_assert_eq!(RejectReason::from(d1), reason);

        let wj = WireJoinRefusal::from(&refusal);
        let Ok(j2) = serde_json::to_string(&wj) else {
            prop_assert!(false, "WireJoinRefusal serialize failed");
            return Ok(());
        };
        let Ok(d2) = serde_json::from_str::<WireJoinRefusal>(&j2) else {
            prop_assert!(false, "WireJoinRefusal deserialize failed");
            return Ok(());
        };
        prop_assert_eq!(JoinRefusal::from(d2), refusal);

        let we = WireError::from(&err);
        let Ok(j3) = serde_json::to_string(&we) else {
            prop_assert!(false, "WireError serialize failed");
            return Ok(());
        };
        let Ok(d3) = serde_json::from_str::<WireError>(&j3) else {
            prop_assert!(false, "WireError deserialize failed");
            return Ok(());
        };
        prop_assert_eq!(IngestError::from(d3), err);
    }

    #[test]
    fn prop_wire_exclusion_and_offer_roundtrip(
        send in prop::collection::vec(any::<EventId>(), 0..4),
        withheld in prop::collection::vec((any::<EventId>(), arb_exclusion()), 0..4),
        refused_by_remote in prop::collection::vec(any::<EventId>(), 0..4),
    ) {
        for &(_, ex) in &withheld {
            let wex = WireExclusion::from(&ex);
            prop_assert_eq!(Exclusion::from(wex), ex);
        }
        let offer = Offer {
            send,
            withheld,
            refused_by_remote,
        };
        let wire = WireOffer::from(&offer);
        let Ok(json) = serde_json::to_string(&wire) else {
            prop_assert!(false, "WireOffer serialize failed");
            return Ok(());
        };
        let Ok(decoded) = serde_json::from_str::<WireOffer>(&json) else {
            prop_assert!(false, "WireOffer deserialize failed");
            return Ok(());
        };
        prop_assert_eq!(Offer::from(decoded), offer);
    }

    #[test]
    fn prop_hello_and_hello_reply_roundtrip_and_deny_unknown(
        name in arb_str(),
        scope in arb_str(),
        trust_domain in arb_str(),
        capacity in 0usize..1_000usize,
        retention in prop::option::of(any::<u64>()),
        now in any::<u64>(),
        summary in prop::collection::vec((any::<[u8; 32]>(), any::<[u8; 32]>()), 0..3),
        refused in prop::collection::vec(any::<EventId>(), 0..3),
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
        let Ok(mut h_val) = serde_json::to_value(&hello) else {
            prop_assert!(false, "Hello to_value failed");
            return Ok(());
        };
        let Ok(h_back) = serde_json::from_value::<Hello>(h_val.clone()) else {
            prop_assert!(false, "Hello from_value failed");
            return Ok(());
        };
        prop_assert_eq!(h_back, hello);
        if let Some(m) = h_val.as_object_mut() {
            m.insert(String::from("unknown_field"), serde_json::json!(true));
        }
        prop_assert!(serde_json::from_value::<Hello>(h_val).is_err());

        let reply = HelloReply {
            name,
            summary,
            refused,
            ids: Vec::new(),
        };
        let Ok(r_json) = serde_json::to_string(&reply) else {
            prop_assert!(false, "HelloReply serialize failed");
            return Ok(());
        };
        let Ok(r_back) = serde_json::from_str::<HelloReply>(&r_json) else {
            prop_assert!(false, "HelloReply deserialize failed");
            return Ok(());
        };
        prop_assert_eq!(r_back, reply);
    }

    #[test]
    fn prop_client_and_server_transfer_roundtrip(
        env in arb_envelope(),
        event_id in any::<EventId>(),
        outcome in arb_outcome(),
    ) {
        prop_assert_eq!(EXCHANGE_ALPN, b"/id-fed-exchange/1");

        let ct = ClientTransfer {
            ids: Vec::new(),
            versions: vec![WireEnvelope::from(&env)],
        };
        let Ok(ct_json) = serde_json::to_string(&ct) else {
            prop_assert!(false, "ClientTransfer serialize failed");
            return Ok(());
        };
        let Ok(ct_back) = serde_json::from_str::<ClientTransfer>(&ct_json) else {
            prop_assert!(false, "ClientTransfer deserialize failed");
            return Ok(());
        };
        prop_assert_eq!(ct_back, ct);

        let st = ServerTransfer {
            outcomes: vec![(event_id, Ok(WireOutcome::from(&outcome)))],
            offer: WireOffer::default(),
            versions: vec![WireEnvelope::from(&env)],
        };
        let Ok(st_json) = serde_json::to_string(&st) else {
            prop_assert!(false, "ServerTransfer serialize failed");
            return Ok(());
        };
        let Ok(st_back) = serde_json::from_str::<ServerTransfer>(&st_json) else {
            prop_assert!(false, "ServerTransfer deserialize failed");
            return Ok(());
        };
        prop_assert_eq!(st_back, st);
    }
}
