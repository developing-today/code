//! Property-based tests for `id_sync::federation::exchange_net` wire conversion
//! bijections, JSON serialization round-trips, 64-byte signature validation, and
//! `deny_unknown_fields` enforcement.

use id_sync::federation::exchange_net::{
    EXCHANGE_ALPN, WireEnvelope, WireError, WireExclusion, WireJoinRefusal, WireOffer, WireOutcome,
    from_wire_outcome, to_wire_outcome,
};
use id_sync::federation::record_join::JoinRefusal;
use id_sync::federation::slices::b07_conflict_report::{IngestError, IngestOutcome};
use id_sync::federation::slices::b08_sync_scope::Exclusion;
use id_sync::federation::slices::b09_anti_entropy::Offer;
use id_sync::federation::slices::b32_ingest_gate::{Envelope, RejectReason};
use proptest::prelude::*;

fn arb_sig64() -> impl Strategy<Value = [u8; 64]> {
    prop::collection::vec(any::<u8>(), 64).prop_map(|bytes| {
        let mut out = [0u8; 64];
        out.copy_from_slice(&bytes);
        out
    })
}

fn arb_envelope() -> impl Strategy<Value = Envelope> {
    (
        "[a-z0-9_-]{0,24}",
        any::<[u8; 32]>(),
        prop::option::of(arb_sig64()),
        "[a-z0-9:/_-]{0,24}",
        prop::collection::vec(any::<u8>(), 0..=64),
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
        ("[a-z]{1,12}", "[a-z]{1,12}")
            .prop_map(|(claimed, bound_to)| { RejectReason::SignerMismatch { claimed, bound_to } }),
        Just(RejectReason::InvalidSignature),
        Just(RejectReason::SemanticInvalid),
        "[a-z:/]{1,16}".prop_map(|scope| RejectReason::NotAuthorized { scope }),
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

fn arb_offer() -> impl Strategy<Value = Offer> {
    (
        prop::collection::vec(any::<[u8; 32]>(), 0..=8),
        prop::collection::vec((any::<[u8; 32]>(), arb_exclusion()), 0..=8),
        prop::collection::vec(any::<[u8; 32]>(), 0..=8),
    )
        .prop_map(|(send, withheld, refused_by_remote)| Offer {
            send,
            withheld,
            refused_by_remote,
        })
}

#[test]
fn exchange_alpn_and_enum_bijections_are_exact() {
    assert_eq!(EXCHANGE_ALPN, b"/id-fed-exchange/1");

    let exclusions = [
        Exclusion::OutsideScope,
        Exclusion::TenantBoundary,
        Exclusion::NotAuthorized,
        Exclusion::DeletedByPolicy,
        Exclusion::ExpiredRetention,
    ];
    for ex in exclusions {
        let wire = WireExclusion::from(&ex);
        let back = Exclusion::from(wire);
        assert_eq!(back, ex);
    }

    let refusals = [
        JoinRefusal::BodyNotEnvelope,
        JoinRefusal::BodyNotValidRecord,
        JoinRefusal::EventIdMismatch,
        JoinRefusal::ObjectMismatch,
        JoinRefusal::SignerMismatch,
    ];
    for r in refusals {
        let wire = WireJoinRefusal::from(&r);
        let back = JoinRefusal::from(wire);
        assert_eq!(back, r);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn wire_envelope_roundtrip_conversion_and_json(env in arb_envelope()) {
        let wire = WireEnvelope::from(&env);
        let json = serde_json::to_string(&wire)
            .map_err(|err| TestCaseError::fail(format!("WireEnvelope serialize failed: {err}")))?;
        let decoded: WireEnvelope = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("WireEnvelope deserialize failed: {err}")))?;
        prop_assert_eq!(&decoded, &wire);
        let back: Envelope = decoded.into();
        prop_assert_eq!(back, env);
    }

    #[test]
    fn wire_envelope_rejects_non_64_byte_signature_and_unknown_fields(
        sig_len in (0usize..=128).prop_filter("non-64 signature length", |&n| n != 64),
        fill in any::<u8>(),
    ) {
        let bad_sig = vec![fill; sig_len];
        // WireEnvelope fields verifying_key/payload_digest/event_id are [u8; 32]
        // (federation/exchange_net.rs:76,85,87); json! cannot take [0u8; 32]
        // repeat syntax, so hoist a Vec<u8> of the same 32 zero bytes.
        let zero32 = vec![0u8; 32];
        let bad_json = serde_json::json!({
            "signer": "alice",
            "verifying_key": zero32.clone(),
            "signature": bad_sig,
            "scope": "world/main",
            "payload": [],
            "payload_digest": zero32.clone(),
            "event_id": zero32.clone(),
            "issued_at": 42u64,
        });
        prop_assert!(serde_json::from_value::<WireEnvelope>(bad_json).is_err());

        let unknown_field_json = serde_json::json!({
            "signer": "alice",
            "verifying_key": zero32.clone(),
            "signature": serde_json::Value::Null,
            "scope": "world/main",
            "payload": [],
            "payload_digest": zero32.clone(),
            "event_id": zero32.clone(),
            "issued_at": 42u64,
            "unexpected": true,
        });
        prop_assert!(serde_json::from_value::<WireEnvelope>(unknown_field_json).is_err());
    }

    #[test]
    fn wire_outcome_result_roundtrip_all_variants(
        result in prop_oneof![
            arb_ingest_outcome().prop_map(Ok),
            arb_ingest_error().prop_map(Err),
        ],
    ) {
        let wire = to_wire_outcome(&result);
        let json = serde_json::to_string(&wire)
            .map_err(|err| TestCaseError::fail(format!("WireOutcomeResult serialize failed: {err}")))?;
        let decoded: Result<WireOutcome, WireError> = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("WireOutcomeResult deserialize failed: {err}")))?;
        prop_assert_eq!(&decoded, &wire);
        let back = from_wire_outcome(decoded);
        prop_assert_eq!(back, result);
    }

    #[test]
    fn wire_offer_roundtrip_and_deny_unknown_fields(offer in arb_offer()) {
        let wire = WireOffer::from(&offer);
        let json = serde_json::to_string(&wire)
            .map_err(|err| TestCaseError::fail(format!("WireOffer serialize failed: {err}")))?;
        let decoded: WireOffer = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("WireOffer deserialize failed: {err}")))?;
        prop_assert_eq!(&decoded, &wire);
        let back: Offer = decoded.into();
        prop_assert_eq!(back, offer);

        let unknown_json = serde_json::json!({
            "send": [],
            "withheld": [],
            "refused_by_remote": [],
            "extra_key": 123,
        });
        prop_assert!(serde_json::from_value::<WireOffer>(unknown_json).is_err());
    }
}
