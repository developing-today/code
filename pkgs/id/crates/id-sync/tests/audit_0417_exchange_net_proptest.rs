//! Property-based audit suite for `id_sync::federation::exchange_net` wire codecs
//! (Refs #4406, #25105).
//!
//! Covers lossless conversions and `serde_json` round-trips for `WireEnvelope`,
//! `WireOutcome`, `WireRejectReason`, `WireJoinRefusal`, `WireError`,
//! `WireExclusion`, `WireOffer`, `Hello`, `HelloReply`, `ClientTransfer`, and
//! `ServerTransfer`, plus fail-closed `deny_unknown_fields` and 64-byte
//! signature length validation.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::federation::exchange_net::{
    ClientTransfer, EXCHANGE_ALPN, Hello, HelloReply, ServerTransfer, WireEnvelope, WireExclusion,
    WireOffer, from_wire_outcome, to_wire_outcome,
};
use id_sync::federation::record_join::JoinRefusal;
use id_sync::federation::slices::b07_conflict_report::{IngestError, IngestOutcome};
use id_sync::federation::slices::b08_sync_scope::Exclusion;
use id_sync::federation::slices::b09_anti_entropy::Offer;
use id_sync::federation::slices::b32_ingest_gate::{Envelope, RejectReason, payload_digest};
use proptest::prelude::*;

fn arb_sig64() -> impl Strategy<Value = [u8; 64]> {
    (any::<[u8; 32]>(), any::<[u8; 32]>()).prop_map(|(a, b)| {
        let mut out = [0_u8; 64];
        out[..32].copy_from_slice(&a);
        out[32..].copy_from_slice(&b);
        out
    })
}

fn arb_envelope() -> impl Strategy<Value = Envelope> {
    (
        "[a-z0-9._-]{0,20}",
        any::<[u8; 32]>(),
        prop::option::of(arb_sig64()),
        "[a-z0-9._/-]{0,20}",
        prop::collection::vec(any::<u8>(), 0..=64),
        any::<[u8; 32]>(),
        any::<u64>(),
    )
        .prop_map(
            |(signer, verifying_key, signature, scope, payload, event_id, issued_at)| {
                let digest = payload_digest(&payload);
                Envelope {
                    signer,
                    verifying_key,
                    signature,
                    scope,
                    payload,
                    payload_digest: digest,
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
        ("[a-z0-9-]{1,12}", "[a-z0-9-]{1,12}")
            .prop_map(|(claimed, bound_to)| RejectReason::SignerMismatch { claimed, bound_to }),
        Just(RejectReason::InvalidSignature),
        Just(RejectReason::SemanticInvalid),
        "[a-z0-9/-]{1,12}".prop_map(|scope| RejectReason::NotAuthorized { scope }),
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

proptest! {
    #[test]
    fn wire_envelope_bijection_json_roundtrip_and_signature_len_guard(
        envelope in arb_envelope(),
        bad_sig in prop::collection::vec(any::<u8>(), 0..=80).prop_filter("len != 64", |v| v.len() != 64),
    ) {
        prop_assert_eq!(EXCHANGE_ALPN, b"/id-fed-exchange/1");

        let wire = WireEnvelope::from(&envelope);
        let json_bytes = serde_json::to_vec(&wire).expect("serialize WireEnvelope");
        let parsed: WireEnvelope = serde_json::from_slice(&json_bytes).expect("deserialize WireEnvelope");
        prop_assert_eq!(parsed.clone(), wire);
        let back: Envelope = parsed.into();
        prop_assert_eq!(back, envelope);

        // Unknown field rejected by deny_unknown_fields.
        let mut value: serde_json::Value = serde_json::from_slice(&json_bytes).expect("json value");
        value
            .as_object_mut()
            .expect("object")
            .insert("unexpected_extra".to_owned(), serde_json::json!(1));
        prop_assert!(serde_json::from_value::<WireEnvelope>(value).is_err());

        // Non-64-byte signature array rejected by de_signature.
        let mut bad_val: serde_json::Value = serde_json::from_slice(&json_bytes).expect("json value");
        bad_val
            .as_object_mut()
            .expect("object")
            .insert("signature".to_owned(), serde_json::json!(bad_sig));
        prop_assert!(serde_json::from_value::<WireEnvelope>(bad_val).is_err());
    }

    #[test]
    fn wire_outcome_error_and_offer_bijections_roundtrip(
        outcome in arb_ingest_outcome(),
        error in arb_ingest_error(),
        send in prop::collection::vec(any::<[u8; 32]>(), 0..6),
        withheld in prop::collection::vec((any::<[u8; 32]>(), arb_exclusion()), 0..6),
        refused_by_remote in prop::collection::vec(any::<[u8; 32]>(), 0..6),
    ) {
        // Ok outcome round-trip through WireOutcomeResult + JSON.
        let ok_res: Result<IngestOutcome, IngestError> = Ok(outcome);
        let wire_ok = to_wire_outcome(&ok_res);
        let ok_json = serde_json::to_vec(&wire_ok).expect("serialize ok outcome");
        let ok_parsed = serde_json::from_slice(&ok_json).expect("deserialize ok outcome");
        prop_assert_eq!(from_wire_outcome(ok_parsed), ok_res);

        // Err outcome round-trip through WireOutcomeResult + JSON.
        let err_res: Result<IngestOutcome, IngestError> = Err(error);
        let wire_err = to_wire_outcome(&err_res);
        let err_json = serde_json::to_vec(&wire_err).expect("serialize err outcome");
        let err_parsed = serde_json::from_slice(&err_json).expect("deserialize err outcome");
        prop_assert_eq!(from_wire_outcome(err_parsed), err_res);

        // Offer <-> WireOffer + WireExclusion round-trip + deny_unknown_fields.
        let offer = Offer {
            send,
            withheld,
            refused_by_remote,
        };
        let wire_offer = WireOffer::from(&offer);
        let offer_json = serde_json::to_vec(&wire_offer).expect("serialize WireOffer");
        let parsed_offer: WireOffer = serde_json::from_slice(&offer_json).expect("deserialize WireOffer");
        prop_assert_eq!(Offer::from(parsed_offer), offer);

        let mut offer_val: serde_json::Value = serde_json::from_slice(&offer_json).expect("json value");
        offer_val
            .as_object_mut()
            .expect("object")
            .insert("rogue".to_owned(), serde_json::json!(true));
        prop_assert!(serde_json::from_value::<WireOffer>(offer_val).is_err());
    }

    #[test]
    fn exchange_protocol_frames_roundtrip_and_reject_unknown_fields(
        name in "[a-z0-9-]{1,16}",
        scope in "[a-z0-9/-]{1,16}",
        trust_domain in "[a-z0-9.-]{1,16}",
        capacity in 0_usize..10_000,
        retention in prop::option::of(any::<u64>()),
        now in any::<u64>(),
        summary in prop::collection::vec((any::<[u8; 32]>(), any::<[u8; 32]>()), 0..4),
        refused in prop::collection::vec(any::<[u8; 32]>(), 0..4),
        ids in prop::collection::vec((any::<[u8; 32]>(), prop::collection::vec(any::<[u8; 32]>(), 0..3)), 0..3),
        env in arb_envelope(),
        outcome in arb_ingest_outcome(),
        ex in arb_exclusion(),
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
        let hello_json = serde_json::to_vec(&hello).expect("serialize Hello");
        let hello_back: Hello = serde_json::from_slice(&hello_json).expect("deserialize Hello");
        prop_assert_eq!(hello_back, hello);

        let reply = HelloReply {
            name,
            summary,
            refused,
            ids: ids.clone(),
        };
        let reply_json = serde_json::to_vec(&reply).expect("serialize HelloReply");
        let reply_back: HelloReply = serde_json::from_slice(&reply_json).expect("deserialize HelloReply");
        prop_assert_eq!(reply_back, reply);

        let wire_env = WireEnvelope::from(&env);
        let client_tx = ClientTransfer {
            ids,
            versions: vec![wire_env.clone()],
        };
        let client_json = serde_json::to_vec(&client_tx).expect("serialize ClientTransfer");
        let client_back: ClientTransfer = serde_json::from_slice(&client_json).expect("deserialize ClientTransfer");
        prop_assert_eq!(client_back, client_tx);

        let server_tx = ServerTransfer {
            outcomes: vec![(env.event_id, to_wire_outcome(&Ok(outcome)))],
            offer: WireOffer {
                send: vec![env.event_id],
                withheld: vec![(env.event_id, WireExclusion::from(&ex))],
                refused_by_remote: Vec::new(),
            },
            versions: vec![wire_env],
        };
        let server_json = serde_json::to_vec(&server_tx).expect("serialize ServerTransfer");
        let server_back: ServerTransfer = serde_json::from_slice(&server_json).expect("deserialize ServerTransfer");
        prop_assert_eq!(server_back, server_tx);

        // Verify deny_unknown_fields on Hello frame.
        let mut v: serde_json::Value = serde_json::from_slice(&hello_json).expect("json value");
        v.as_object_mut()
            .expect("object")
            .insert("extra".to_owned(), serde_json::json!("nope"));
        prop_assert!(serde_json::from_value::<Hello>(v).is_err());
    }
}
