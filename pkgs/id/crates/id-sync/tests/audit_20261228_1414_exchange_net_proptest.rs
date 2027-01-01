//! Property-based audit suite for `id_sync::federation::exchange_net` wire types
//! (`Refs #4406`, `Refs #25105`).
//!
//! Covers:
//! - Lossless `Envelope` <-> `WireEnvelope` conversion plus `serde_json` and
//!   `postcard` round-trips for both signed and unsigned envelopes.
//! - Lossless `Exclusion` <-> `WireExclusion` and `Offer` <-> `WireOffer`
//!   conversion plus `serde_json` and `postcard` round-trips.
//! - Lossless `to_wire_outcome()` / `from_wire_outcome()` round-trips across all
//!   `IngestOutcome` and `IngestError` variants (including `RejectReason` and
//!   `JoinRefusal`).
//! - Fail-closed JSON deserialization for wrong signature length and unknown
//!   fields (`#[serde(deny_unknown_fields)]`).

use id_sync::federation::exchange_net::{
    EXCHANGE_ALPN, WireEnvelope, WireExclusion, WireOffer, WireOutcomeResult, from_wire_outcome,
    to_wire_outcome,
};
use id_sync::federation::record_join::JoinRefusal;
use id_sync::federation::slices::b07_conflict_report::{IngestError, IngestOutcome};
use id_sync::federation::slices::b08_sync_scope::Exclusion;
use id_sync::federation::slices::b09_anti_entropy::Offer;
use id_sync::federation::slices::b32_ingest_gate::{Envelope, RejectReason, payload_digest};
use proptest::prelude::*;

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9/_-]{0,14}"
}

fn arb_envelope() -> impl Strategy<Value = Envelope> {
    (
        arb_ident(),
        prop::array::uniform32(any::<u8>()),
        prop::option::of(prop::collection::vec(any::<u8>(), 64..=64)),
        arb_ident(),
        prop::collection::vec(any::<u8>(), 0..64),
        prop::array::uniform32(any::<u8>()),
        any::<u64>(),
    )
        .prop_map(
            |(signer, verifying_key, sig_vec, scope, payload, event_id, issued_at)| {
                let signature = sig_vec.and_then(|v| <[u8; 64]>::try_from(v).ok());
                let digest = payload_digest(&payload);
                Envelope {
                    signer,
                    verifying_key,
                    signature,
                    scope,
                    payload_digest: digest,
                    payload,
                    event_id,
                    issued_at,
                }
            },
        )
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
        prop::array::uniform32(any::<u8>()).prop_map(IngestOutcome::Conflict),
        prop::array::uniform32(any::<u8>()).prop_map(IngestOutcome::Resolved),
        Just(IngestOutcome::Held),
    ]
}

fn arb_ingest_error() -> impl Strategy<Value = IngestError> {
    prop_oneof![
        Just(IngestError::Rejected(RejectReason::Unsigned)),
        Just(IngestError::Rejected(RejectReason::UnknownSigner)),
        Just(IngestError::Rejected(RejectReason::InvalidSignature)),
        Just(IngestError::Rejected(RejectReason::SemanticInvalid)),
        arb_ident().prop_map(|scope| IngestError::Rejected(RejectReason::NotAuthorized { scope })),
        arb_join_refusal().prop_map(IngestError::JoinRefused),
        Just(IngestError::MalformedVersion),
        prop::array::uniform32(any::<u8>()).prop_map(IngestError::ForeignParent),
        prop::array::uniform32(any::<u8>()).prop_map(|key| IngestError::ResolutionRequired { key }),
        prop::array::uniform32(any::<u8>()).prop_map(|named| IngestError::NotAResolution { named }),
        Just(IngestError::RedundantParents),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn wire_envelope_roundtrip_conversion_and_serde(
        env in arb_envelope(),
    ) {
        prop_assert_eq!(EXCHANGE_ALPN, b"/id-fed-exchange/1");

        let wire = WireEnvelope::from(&env);
        let back = Envelope::from(wire.clone());
        prop_assert_eq!(&back, &env);

        let json_res = serde_json::to_string(&wire);
        prop_assert!(json_res.is_ok());
        if let Ok(json) = json_res {
            let dec: Result<WireEnvelope, _> = serde_json::from_str(&json);
            prop_assert!(dec.is_ok());
            if let Ok(roundtrip) = dec {
                prop_assert_eq!(roundtrip, wire.clone());
            }
        }

        let bin_res = postcard::to_allocvec(&wire);
        prop_assert!(bin_res.is_ok());
        if let Ok(bin) = bin_res {
            let dec: Result<WireEnvelope, _> = postcard::from_bytes(&bin);
            prop_assert!(dec.is_ok());
            if let Ok(roundtrip) = dec {
                prop_assert_eq!(roundtrip, wire);
            }
        }
    }

    #[test]
    fn wire_exclusion_and_wire_offer_roundtrip_and_serde(
        send in prop::collection::vec(prop::array::uniform32(any::<u8>()), 0..6),
        withheld in prop::collection::vec(
            (prop::array::uniform32(any::<u8>()), arb_exclusion()),
            0..6,
        ),
        refused_by_remote in prop::collection::vec(prop::array::uniform32(any::<u8>()), 0..6),
    ) {
        for (_, ex) in &withheld {
            let wex = WireExclusion::from(ex);
            let back = Exclusion::from(wex);
            prop_assert_eq!(back, *ex);
        }

        let offer = Offer {
            send,
            withheld,
            refused_by_remote,
        };
        let wire = WireOffer::from(&offer);
        let back = Offer::from(wire.clone());
        prop_assert_eq!(&back, &offer);

        if let Ok(json) = serde_json::to_string(&wire) {
            let dec: Result<WireOffer, _> = serde_json::from_str(&json);
            prop_assert!(dec.is_ok());
            if let Ok(roundtrip) = dec {
                prop_assert_eq!(roundtrip, wire.clone());
            }
        }

        if let Ok(bin) = postcard::to_allocvec(&wire) {
            let dec: Result<WireOffer, _> = postcard::from_bytes(&bin);
            prop_assert!(dec.is_ok());
            if let Ok(roundtrip) = dec {
                prop_assert_eq!(roundtrip, wire);
            }
        }
    }

    #[test]
    fn wire_outcome_result_roundtrip_across_outcomes_and_errors(
        outcome in arb_ingest_outcome(),
        error in arb_ingest_error(),
    ) {
        let ok_res: Result<IngestOutcome, IngestError> = Ok(outcome);
        let wire_ok = to_wire_outcome(&ok_res);
        prop_assert_eq!(from_wire_outcome(wire_ok.clone()), ok_res);
        if let Ok(json) = serde_json::to_string(&wire_ok) {
            let dec: Result<WireOutcomeResult, _> = serde_json::from_str(&json);
            prop_assert!(dec.is_ok());
            if let Ok(roundtrip) = dec {
                prop_assert_eq!(roundtrip, wire_ok);
            }
        }

        let err_res: Result<IngestOutcome, IngestError> = Err(error);
        let wire_err = to_wire_outcome(&err_res);
        prop_assert_eq!(from_wire_outcome(wire_err.clone()), err_res);
        if let Ok(json) = serde_json::to_string(&wire_err) {
            let dec: Result<WireOutcomeResult, _> = serde_json::from_str(&json);
            prop_assert!(dec.is_ok());
            if let Ok(roundtrip) = dec {
                prop_assert_eq!(roundtrip, wire_err);
            }
        }
    }

    #[test]
    fn wire_json_rejects_bad_signature_length_and_unknown_fields(
        bad_len in prop_oneof![0_usize..64_usize, 65_usize..96_usize],
    ) {
        let sig_bytes = vec![0_u8; bad_len];
        let zero32 = vec![0_u8; 32];
        let bad_sig_json = serde_json::json!({
            "signer": "alice",
            "verifying_key": zero32.clone(),
            "signature": sig_bytes,
            "scope": "sync/a",
            "payload": [],
            "payload_digest": zero32.clone(),
            "event_id": zero32,
            "issued_at": 1_u64,
        });
        let dec: Result<WireEnvelope, _> = serde_json::from_value(bad_sig_json);
        prop_assert!(dec.is_err());

        // WireOffer carries #[serde(deny_unknown_fields)].
        let unknown_field_offer = serde_json::json!({
            "send": [],
            "withheld": [],
            "refused_by_remote": [],
            "extra_unexpected_field": true,
        });
        let dec_offer: Result<WireOffer, _> = serde_json::from_value(unknown_field_offer);
        prop_assert!(dec_offer.is_err());
    }
}
