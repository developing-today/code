//! Property-based tests for `id_sync::federation::exchange_net` (Run 179, Refs #12232).

use id_sync::federation::exchange_net::{
    EXCHANGE_ALPN, Hello, HelloReply, WireEnvelope, WireOffer, WireOutcomeResult,
    from_wire_outcome, to_wire_outcome,
};
use id_sync::federation::record_join::JoinRefusal;
use id_sync::federation::slices::b07_conflict_report::{IngestError, IngestOutcome};
use id_sync::federation::slices::b08_sync_scope::Exclusion;
use id_sync::federation::slices::b09_anti_entropy::Offer;
use id_sync::federation::slices::b32_ingest_gate::{Envelope, RejectReason};
use proptest::prelude::*;

fn signature_opt_strategy() -> impl Strategy<Value = Option<[u8; 64]>> {
    prop::option::of((any::<[u8; 32]>(), any::<[u8; 32]>()).prop_map(|(a, b)| {
        let mut out = [0_u8; 64];
        out[..32].copy_from_slice(&a);
        out[32..].copy_from_slice(&b);
        out
    }))
}

fn envelope_strategy() -> impl Strategy<Value = Envelope> {
    (
        "[a-z0-9._-]{1,24}",
        any::<[u8; 32]>(),
        signature_opt_strategy(),
        "[a-z0-9._/-]{1,24}",
        prop::collection::vec(any::<u8>(), 0..=128),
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
        ("[a-z0-9_-]{1,16}", "[a-z0-9_-]{1,16}")
            .prop_map(|(claimed, bound_to)| RejectReason::SignerMismatch { claimed, bound_to }),
        Just(RejectReason::InvalidSignature),
        Just(RejectReason::SemanticInvalid),
        "[a-z0-9._/-]{1,16}".prop_map(|scope| RejectReason::NotAuthorized { scope }),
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

fn ingest_result_strategy() -> impl Strategy<Value = Result<IngestOutcome, IngestError>> {
    prop_oneof![
        Just(Ok(IngestOutcome::Applied)),
        any::<[u8; 32]>().prop_map(|id| Ok(IngestOutcome::Conflict(id))),
        any::<[u8; 32]>().prop_map(|id| Ok(IngestOutcome::Resolved(id))),
        Just(Ok(IngestOutcome::Held)),
        reject_reason_strategy().prop_map(|r| Err(IngestError::Rejected(r))),
        join_refusal_strategy().prop_map(|r| Err(IngestError::JoinRefused(r))),
        Just(Err(IngestError::MalformedVersion)),
        any::<[u8; 32]>().prop_map(|id| Err(IngestError::ForeignParent(id))),
        any::<[u8; 32]>().prop_map(|key| Err(IngestError::ResolutionRequired { key })),
        any::<[u8; 32]>().prop_map(|named| Err(IngestError::NotAResolution { named })),
        Just(Err(IngestError::RedundantParents)),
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

proptest! {
    #[test]
    fn wire_envelope_json_and_domain_roundtrip(env in envelope_strategy()) {
        prop_assert_eq!(EXCHANGE_ALPN, b"/id-fed-exchange/1");
        let wire = WireEnvelope::from(&env);
        let Ok(json) = serde_json::to_vec(&wire) else {
            return Err(TestCaseError::fail("WireEnvelope JSON serialization should succeed"));
        };
        let Ok(decoded_wire) = serde_json::from_slice::<WireEnvelope>(&json) else {
            return Err(TestCaseError::fail("WireEnvelope JSON deserialization should succeed"));
        };
        prop_assert_eq!(&decoded_wire, &wire);
        let roundtripped = Envelope::from(decoded_wire);
        prop_assert_eq!(roundtripped, env);
    }

    #[test]
    fn wire_envelope_rejects_non_64_byte_signature(
        env in envelope_strategy(),
        bad_len in (0_usize..=128_usize).prop_filter("must not be 64", |n| *n != 64),
    ) {
        let wire = WireEnvelope::from(&env);
        let Ok(mut val) = serde_json::to_value(&wire) else {
            return Err(TestCaseError::fail("WireEnvelope to_value should succeed"));
        };
        let Some(obj) = val.as_object_mut() else {
            return Err(TestCaseError::fail("WireEnvelope JSON should be an object"));
        };
        obj.insert("signature".to_owned(), serde_json::json!(vec![0_u8; bad_len]));
        prop_assert!(serde_json::from_value::<WireEnvelope>(val).is_err());
    }

    #[test]
    fn wire_outcome_result_json_and_domain_roundtrip(res in ingest_result_strategy()) {
        let wire = to_wire_outcome(&res);
        let Ok(json) = serde_json::to_vec(&wire) else {
            return Err(TestCaseError::fail("WireOutcomeResult JSON serialization should succeed"));
        };
        let Ok(decoded_wire) = serde_json::from_slice::<WireOutcomeResult>(&json) else {
            return Err(TestCaseError::fail("WireOutcomeResult JSON deserialization should succeed"));
        };
        let back = from_wire_outcome(decoded_wire);
        prop_assert_eq!(back, res);
    }

    #[test]
    fn wire_offer_and_hello_roundtrip_and_deny_unknown_fields(
        send in prop::collection::vec(any::<[u8; 32]>(), 0..=8),
        withheld in prop::collection::vec((any::<[u8; 32]>(), exclusion_strategy()), 0..=8),
        refused_by_remote in prop::collection::vec(any::<[u8; 32]>(), 0..=8),
        name in "[a-z0-9_-]{1,16}",
        scope in "[a-z0-9._/-]{1,16}",
        trust_domain in "[a-z0-9._-]{1,16}",
        capacity in 0_usize..=1024_usize,
        retention in prop::option::of(any::<u64>()),
        now in any::<u64>(),
    ) {
        let offer = Offer {
            send,
            withheld,
            refused_by_remote,
        };
        let wire_offer = WireOffer::from(&offer);
        let Ok(offer_json) = serde_json::to_vec(&wire_offer) else {
            return Err(TestCaseError::fail("WireOffer JSON serialization should succeed"));
        };
        let Ok(decoded_offer) = serde_json::from_slice::<WireOffer>(&offer_json) else {
            return Err(TestCaseError::fail("WireOffer JSON deserialization should succeed"));
        };
        prop_assert_eq!(Offer::from(decoded_offer), offer);

        let hello = Hello {
            name: name.clone(),
            scope,
            trust_domain,
            capacity,
            retention,
            now,
            summary: Vec::new(),
            refused: Vec::new(),
        };
        let Ok(mut hello_val) = serde_json::to_value(&hello) else {
            return Err(TestCaseError::fail("Hello to_value should succeed"));
        };
        let Ok(decoded_hello) = serde_json::from_value::<Hello>(hello_val.clone()) else {
            return Err(TestCaseError::fail("Hello from_value should succeed"));
        };
        prop_assert_eq!(decoded_hello, hello);
        if let Some(obj) = hello_val.as_object_mut() {
            obj.insert("unexpected_field".to_owned(), serde_json::json!(true));
        }
        prop_assert!(serde_json::from_value::<Hello>(hello_val).is_err());

        let reply = HelloReply {
            name,
            summary: Vec::new(),
            refused: Vec::new(),
            ids: Vec::new(),
        };
        let Ok(mut reply_val) = serde_json::to_value(&reply) else {
            return Err(TestCaseError::fail("HelloReply to_value should succeed"));
        };
        let Ok(decoded_reply) = serde_json::from_value::<HelloReply>(reply_val.clone()) else {
            return Err(TestCaseError::fail("HelloReply from_value should succeed"));
        };
        prop_assert_eq!(decoded_reply, reply);
        if let Some(obj) = reply_val.as_object_mut() {
            obj.insert("unexpected_field".to_owned(), serde_json::json!(1));
        }
        prop_assert!(serde_json::from_value::<HelloReply>(reply_val).is_err());
    }
}
