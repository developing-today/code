//! Property-based tests for `id_sync::federation::exchange_net` wire types
//! (#12232, #4406, #20785).
//!
//! Verifies:
//! - Bijective domain <-> wire conversion round-trips for `Envelope`,
//!   `IngestOutcome`, `RejectReason`, `JoinRefusal`, `IngestError`,
//!   `Exclusion`, `Offer`, and `to_wire_outcome` / `from_wire_outcome`.
//! - JSON serialization round-trips for all wire frame types (`WireEnvelope`,
//!   `WireOffer`, `Hello`, `HelloReply`, `ClientTransfer`, `ServerTransfer`).
//! - Strict rejection of malformed signature lengths (`!= 64` bytes) in
//!   `WireEnvelope` deserialization without panicking.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::federation::exchange_net::{
    ClientTransfer, Hello, HelloReply, ServerTransfer, WireEnvelope, WireError, WireExclusion,
    WireJoinRefusal, WireOffer, WireOutcome, WireRejectReason, from_wire_outcome, to_wire_outcome,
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
        let mut out = [0_u8; 64];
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

fn arb_ingest_outcome() -> impl Strategy<Value = IngestOutcome> {
    prop_oneof![
        Just(IngestOutcome::Applied),
        arb_bytes32().prop_map(IngestOutcome::Conflict),
        arb_bytes32().prop_map(IngestOutcome::Resolved),
        Just(IngestOutcome::Held),
    ]
}

fn arb_reject_reason() -> impl Strategy<Value = RejectReason> {
    prop_oneof![
        Just(RejectReason::Unsigned),
        Just(RejectReason::UnknownSigner),
        ("[a-z]{1,8}", "[a-z]{1,8}")
            .prop_map(|(claimed, bound_to)| { RejectReason::SignerMismatch { claimed, bound_to } }),
        Just(RejectReason::InvalidSignature),
        Just(RejectReason::SemanticInvalid),
        "[a-z:/]{1,12}".prop_map(|scope| RejectReason::NotAuthorized { scope }),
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

fn arb_offer() -> impl Strategy<Value = Offer> {
    (
        prop::collection::vec(arb_bytes32(), 0..4),
        prop::collection::vec((arb_bytes32(), arb_exclusion()), 0..4),
        prop::collection::vec(arb_bytes32(), 0..4),
    )
        .prop_map(|(send, withheld, refused_by_remote)| Offer {
            send,
            withheld,
            refused_by_remote,
        })
}

proptest! {
    /// `Envelope <-> WireEnvelope` conversion and JSON round-trip are exact
    /// bijections for both `None` and 64-byte `Some` signatures.
    #[test]
    fn wire_envelope_bijection_and_json_roundtrip(envelope in arb_envelope()) {
        let wire = WireEnvelope::from(&envelope);
        let json = serde_json::to_vec(&wire).unwrap();
        let decoded_wire: WireEnvelope = serde_json::from_slice(&json).unwrap();
        prop_assert_eq!(&decoded_wire, &wire);
        let back: Envelope = decoded_wire.into();
        prop_assert_eq!(back, envelope);
    }

    /// `WireEnvelope` deserialization rejects any signature whose byte length
    /// is not 64, without panicking.
    #[test]
    fn wire_envelope_rejects_bad_signature_length(
        envelope in arb_envelope(),
        bad_sig in prop::collection::vec(any::<u8>(), 0..=128)
            .prop_filter("length must not be 64", |v| v.len() != 64),
    ) {
        let wire = WireEnvelope::from(&envelope);
        let mut val = serde_json::to_value(&wire).unwrap();
        val["signature"] = serde_json::Value::Array(
            bad_sig
                .into_iter()
                .map(|b| serde_json::Value::Number(b.into()))
                .collect(),
        );
        let err = serde_json::from_value::<WireEnvelope>(val).unwrap_err();
        prop_assert!(
            err.to_string().contains("signature is not 64 bytes"),
            "unexpected error: {err}"
        );
    }

    /// All ingest outcome and error variants round-trip losslessly across
    /// domain <-> wire conversions and JSON encoding.
    #[test]
    fn wire_outcome_and_error_bijection(
        outcome in arb_ingest_outcome(),
        error in arb_ingest_error(),
    ) {
        let ok_res: Result<IngestOutcome, IngestError> = Ok(outcome);
        let wire_ok = to_wire_outcome(&ok_res);
        let ok_json = serde_json::to_vec(&wire_ok).unwrap();
        let wire_ok_back: Result<WireOutcome, WireError> =
            serde_json::from_slice(&ok_json).unwrap();
        prop_assert_eq!(from_wire_outcome(wire_ok_back), ok_res);

        let err_res: Result<IngestOutcome, IngestError> = Err(error.clone());
        let wire_err = to_wire_outcome(&err_res);
        let err_json = serde_json::to_vec(&wire_err).unwrap();
        let wire_err_back: Result<WireOutcome, WireError> =
            serde_json::from_slice(&err_json).unwrap();
        prop_assert_eq!(from_wire_outcome(wire_err_back), err_res);

        // Also exercise standalone WireRejectReason, WireJoinRefusal, WireExclusion.
        if let IngestError::Rejected(reason) = &error {
            let wr = WireRejectReason::from(reason);
            let back: RejectReason = wr.into();
            prop_assert_eq!(&back, reason);
        }
        if let IngestError::JoinRefused(refusal) = &error {
            let wj = WireJoinRefusal::from(refusal);
            let back: JoinRefusal = wj.into();
            prop_assert_eq!(&back, refusal);
        }
    }

    /// `Offer <-> WireOffer` and `Exclusion <-> WireExclusion` round-trip
    /// losslessly across conversions and JSON.
    #[test]
    fn wire_offer_and_exclusion_roundtrip(
        offer in arb_offer(),
        exclusion in arb_exclusion(),
    ) {
        let wire_ex = WireExclusion::from(&exclusion);
        let back_ex: Exclusion = wire_ex.into();
        prop_assert_eq!(back_ex, exclusion);

        let wire_offer = WireOffer::from(&offer);
        let json = serde_json::to_vec(&wire_offer).unwrap();
        let decoded: WireOffer = serde_json::from_slice(&json).unwrap();
        prop_assert_eq!(&decoded, &wire_offer);
        let back_offer: Offer = decoded.into();
        prop_assert_eq!(back_offer, offer);
    }

    /// All four session frame types (`Hello`, `HelloReply`, `ClientTransfer`,
    /// `ServerTransfer`) survive JSON serialization round-trips.
    #[test]
    fn session_frames_json_roundtrip(
        name in "[a-z0-9-]{1,12}",
        scope in "[a-z0-9:/]{1,12}",
        trust_domain in "[a-z0-9.]{1,12}",
        capacity in 0_usize..=10_000,
        retention in prop::option::of(any::<u64>()),
        now in any::<u64>(),
        summary in prop::collection::vec((arb_bytes32(), arb_bytes32()), 0..3),
        refused in prop::collection::vec(arb_bytes32(), 0..3),
        ids in prop::collection::vec((arb_bytes32(), prop::collection::vec(arb_bytes32(), 0..3)), 0..3),
        envelopes in prop::collection::vec(arb_envelope(), 0..2),
        offer in arb_offer(),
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

        let wire_versions: Vec<WireEnvelope> = envelopes.iter().map(WireEnvelope::from).collect();
        let client_tx = ClientTransfer {
            ids,
            versions: wire_versions.clone(),
        };
        let client_tx_back: ClientTransfer =
            serde_json::from_slice(&serde_json::to_vec(&client_tx).unwrap()).unwrap();
        prop_assert_eq!(client_tx_back, client_tx);

        let server_tx = ServerTransfer {
            outcomes: vec![([7_u8; 32], to_wire_outcome(&Ok(outcome)))],
            offer: WireOffer::from(&offer),
            versions: wire_versions,
        };
        let server_tx_back: ServerTransfer =
            serde_json::from_slice(&serde_json::to_vec(&server_tx).unwrap()).unwrap();
        prop_assert_eq!(server_tx_back, server_tx);
    }
}
