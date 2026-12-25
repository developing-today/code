//! Run 62 property-based audit tests for `id_sync::federation::exchange_net`.
//!
//! Verifies bijective domain <-> wire conversions (`Envelope`, `IngestOutcome`,
//! `IngestError`, `RejectReason`, `JoinRefusal`, `Exclusion`, `Offer`), JSON
//! round-trips for all four protocol frame structs (`Hello`, `HelloReply`,
//! `ClientTransfer`, `ServerTransfer`), and fail-closed rejection of non-64-byte
//! signatures in `WireEnvelope` deserialization.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::federation::exchange_net::{
    ClientTransfer, EXCHANGE_ALPN, Hello, HelloReply, ServerTransfer, WireEnvelope, WireOffer,
    from_wire_outcome, to_wire_outcome,
};
use id_sync::federation::record_join::JoinRefusal;
use id_sync::federation::slices::b07_conflict_report::{IngestError, IngestOutcome};
use id_sync::federation::slices::b08_sync_scope::Exclusion;
use id_sync::federation::slices::b09_anti_entropy::Offer;
use id_sync::federation::slices::b32_ingest_gate::{Envelope, RejectReason};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_bytes64() -> impl Strategy<Value = [u8; 64]> {
    (arb_bytes32(), arb_bytes32()).prop_map(|(a, b)| {
        let mut out = [0u8; 64];
        out[..32].copy_from_slice(&a);
        out[32..].copy_from_slice(&b);
        out
    })
}

fn arb_envelope() -> impl Strategy<Value = Envelope> {
    (
        "[a-z0-9_-]{0,16}",
        arb_bytes32(),
        prop::option::of(arb_bytes64()),
        "[a-z0-9:/_-]{0,16}",
        prop::collection::vec(any::<u8>(), 0..32),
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
        ("[a-z0-9]{1,12}", "[a-z0-9]{1,12}")
            .prop_map(|(claimed, bound_to)| RejectReason::SignerMismatch { claimed, bound_to }),
        Just(RejectReason::InvalidSignature),
        Just(RejectReason::SemanticInvalid),
        "[a-z0-9:/_-]{1,16}".prop_map(|scope| RejectReason::NotAuthorized { scope }),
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
        arb_bytes32().prop_map(IngestOutcome::Conflict),
        arb_bytes32().prop_map(IngestOutcome::Resolved),
        Just(IngestOutcome::Held),
    ]
}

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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_wire_envelope_json_and_domain_round_trip(env in arb_envelope()) {
        let wire = WireEnvelope::from(&env);
        let json = serde_json::to_vec(&wire).expect("WireEnvelope serializes");
        let decoded: WireEnvelope = serde_json::from_slice(&json).expect("WireEnvelope deserializes");
        prop_assert_eq!(&decoded, &wire);
        let back = Envelope::from(decoded);
        prop_assert_eq!(back, env);
    }

    #[test]
    fn prop_wire_envelope_rejects_non_64_byte_signatures(
        env in arb_envelope(),
        bad_sig in prop_oneof![
            prop::collection::vec(any::<u8>(), 0..64),
            prop::collection::vec(any::<u8>(), 65..96),
        ],
    ) {
        let wire = WireEnvelope::from(&env);
        let mut value = serde_json::to_value(&wire).expect("to_value");
        value["signature"] = serde_json::to_value(bad_sig).expect("sig to_value");
        let err = serde_json::from_value::<WireEnvelope>(value).unwrap_err();
        prop_assert!(
            err.to_string().contains("signature is not 64 bytes"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn prop_wire_outcome_result_and_offer_round_trip(
        outcome_res in prop_oneof![
            arb_ingest_outcome().prop_map(Ok),
            arb_ingest_error().prop_map(Err),
        ],
        send in prop::collection::vec(arb_bytes32(), 0..4),
        withheld in prop::collection::vec((arb_bytes32(), arb_exclusion()), 0..4),
        refused_by_remote in prop::collection::vec(arb_bytes32(), 0..4),
    ) {
        let wire_res = to_wire_outcome(&outcome_res);
        let json_res = serde_json::to_vec(&wire_res).expect("serialize outcome result");
        let dec_res = serde_json::from_slice(&json_res).expect("deserialize outcome result");
        prop_assert_eq!(from_wire_outcome(dec_res), outcome_res);

        let offer = Offer {
            send,
            withheld,
            refused_by_remote,
        };
        let wire_offer = WireOffer::from(&offer);
        let json_offer = serde_json::to_vec(&wire_offer).expect("serialize WireOffer");
        let dec_offer: WireOffer = serde_json::from_slice(&json_offer).expect("deserialize WireOffer");
        prop_assert_eq!(Offer::from(dec_offer), offer);
    }

    #[test]
    fn prop_exchange_protocol_frames_json_round_trip(
        name in "[a-z0-9_-]{1,16}",
        scope in "[a-z0-9:/_-]{1,16}",
        trust_domain in "[a-z0-9.-]{1,16}",
        capacity in 0usize..=10_000usize,
        retention in prop::option::of(any::<u64>()),
        now in any::<u64>(),
        summary in prop::collection::vec((arb_bytes32(), arb_bytes32()), 0..4),
        refused in prop::collection::vec(arb_bytes32(), 0..4),
        ids in prop::collection::vec((arb_bytes32(), prop::collection::vec(arb_bytes32(), 0..3)), 0..3),
        versions in prop::collection::vec(arb_envelope(), 0..2),
        event_id in arb_bytes32(),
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
        let hello_back: Hello =
            serde_json::from_slice(&serde_json::to_vec(&hello).unwrap()).unwrap();
        prop_assert_eq!(hello_back, hello);

        let reply = HelloReply {
            name,
            summary,
            refused,
            ids: ids.clone(),
        };
        let reply_back: HelloReply =
            serde_json::from_slice(&serde_json::to_vec(&reply).unwrap()).unwrap();
        prop_assert_eq!(reply_back, reply);

        let wire_versions: Vec<WireEnvelope> = versions.iter().map(WireEnvelope::from).collect();
        let client = ClientTransfer {
            ids,
            versions: wire_versions.clone(),
        };
        let client_back: ClientTransfer =
            serde_json::from_slice(&serde_json::to_vec(&client).unwrap()).unwrap();
        prop_assert_eq!(client_back, client);

        let server = ServerTransfer {
            outcomes: vec![(event_id, to_wire_outcome(&Ok(outcome)))],
            offer: WireOffer::default(),
            versions: wire_versions,
        };
        let server_back: ServerTransfer =
            serde_json::from_slice(&serde_json::to_vec(&server).unwrap()).unwrap();
        prop_assert_eq!(server_back, server);
    }
}

#[test]
fn exchange_alpn_constant_is_pinned() {
    assert_eq!(EXCHANGE_ALPN, b"/id-fed-exchange/1");
}
