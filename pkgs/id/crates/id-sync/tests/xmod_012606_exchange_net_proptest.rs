//! Property-based tests for `id_sync::federation::exchange_net`.
//!
//! Covers `WireEnvelope` bidirectional `Envelope` conversion and serde
//! round-tripping (including 64-byte signature length enforcement),
//! `to_wire_outcome` / `from_wire_outcome` lossless round-tripping, and
//! `WireExclusion` / `WireOffer` conversion and serialization invariants.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::federation::exchange_net::{
    EXCHANGE_ALPN, WireEnvelope, WireExclusion, WireOffer, from_wire_outcome, to_wire_outcome,
};
use id_sync::federation::record_join::JoinRefusal;
use id_sync::federation::slices::b07_conflict_report::{IngestError, IngestOutcome};
use id_sync::federation::slices::b08_sync_scope::Exclusion;
use id_sync::federation::slices::b09_anti_entropy::Offer;
use id_sync::federation::slices::b32_ingest_gate::Envelope;
use proptest::prelude::*;

fn exclusion_strategy() -> impl Strategy<Value = Exclusion> {
    prop_oneof![
        Just(Exclusion::OutsideScope),
        Just(Exclusion::TenantBoundary),
        Just(Exclusion::NotAuthorized),
        Just(Exclusion::DeletedByPolicy),
        Just(Exclusion::ExpiredRetention),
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

fn sig64_strategy() -> impl Strategy<Value = Option<[u8; 64]>> {
    prop::option::of((any::<[u8; 32]>(), any::<[u8; 32]>()).prop_map(|(a, b)| {
        let mut out = [0u8; 64];
        out[..32].copy_from_slice(&a);
        out[32..].copy_from_slice(&b);
        out
    }))
}

proptest! {
    #[test]
    fn wire_envelope_converts_and_serde_round_trips_losslessly(
        signer in "[a-z0-9_-]{1,24}",
        verifying_key in any::<[u8; 32]>(),
        signature in sig64_strategy(),
        scope in "[a-z0-9:/_-]{1,24}",
        payload in prop::collection::vec(any::<u8>(), 0..=128),
        payload_digest in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        issued_at in any::<u64>(),
    ) {
        prop_assert_eq!(EXCHANGE_ALPN, b"/id-fed-exchange/1");

        let env = Envelope {
            signer,
            verifying_key,
            signature,
            scope,
            payload,
            payload_digest,
            event_id,
            issued_at,
        };
        let wire = WireEnvelope::from(&env);
        let json = serde_json::to_string(&wire).expect("WireEnvelope serializes");
        let parsed: WireEnvelope = serde_json::from_str(&json).expect("WireEnvelope deserializes");
        prop_assert_eq!(&parsed, &wire);

        let back = Envelope::from(parsed);
        prop_assert_eq!(back, env);
    }

    #[test]
    fn wire_envelope_rejects_non_64_byte_signatures(
        bad_len in (0usize..=128).prop_filter("not 64", |&n| n != 64),
    ) {
        let bad_sig: Vec<u8> = vec![0xAB; bad_len];
        let zeros: Vec<u8> = vec![0u8; 32];
        let raw = serde_json::json!({
            "signer": "alice",
            "verifying_key": zeros,
            "signature": bad_sig,
            "scope": "default",
            "payload": [],
            "payload_digest": zeros,
            "event_id": zeros,
            "issued_at": 1u64
        });
        let res: Result<WireEnvelope, _> = serde_json::from_value(raw);
        prop_assert!(res.is_err());
    }

    #[test]
    fn wire_outcome_and_error_round_trip_through_wire_and_serde(
        report_id in any::<[u8; 32]>(),
        parent_id in any::<[u8; 32]>(),
        join_refusal in join_refusal_strategy(),
    ) {
        let cases: Vec<Result<IngestOutcome, IngestError>> = vec![
            Ok(IngestOutcome::Applied),
            Ok(IngestOutcome::Conflict(report_id)),
            Ok(IngestOutcome::Resolved(report_id)),
            Ok(IngestOutcome::Held),
            Err(IngestError::MalformedVersion),
            Err(IngestError::ForeignParent(parent_id)),
            Err(IngestError::RedundantParents),
            Err(IngestError::JoinRefused(join_refusal)),
        ];

        for original in cases {
            let wire = to_wire_outcome(&original);
            let json = serde_json::to_string(&wire).expect("WireOutcomeResult serializes");
            let parsed = serde_json::from_str(&json).expect("WireOutcomeResult deserializes");
            let back = from_wire_outcome(parsed);
            prop_assert_eq!(back, original);
        }
    }

    #[test]
    fn wire_offer_and_exclusion_round_trip_losslessly(
        send in prop::collection::vec(any::<[u8; 32]>(), 0..=8),
        withheld in prop::collection::vec((any::<[u8; 32]>(), exclusion_strategy()), 0..=8),
        refused_by_remote in prop::collection::vec(any::<[u8; 32]>(), 0..=8),
    ) {
        for (_, ex) in &withheld {
            let w_ex = WireExclusion::from(ex);
            prop_assert_eq!(Exclusion::from(w_ex), *ex);
        }

        let offer = Offer {
            send,
            withheld,
            refused_by_remote,
        };
        let wire = WireOffer::from(&offer);
        let json = serde_json::to_string(&wire).expect("WireOffer serializes");
        let parsed: WireOffer = serde_json::from_str(&json).expect("WireOffer deserializes");
        prop_assert_eq!(&parsed, &wire);
        prop_assert_eq!(Offer::from(parsed), offer);
    }
}
