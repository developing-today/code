#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::federation::exchange_net`
//! (Run 73 audit, Refs #4406, Refs #20785).

use id_sync::federation::exchange_net::{
    EXCHANGE_ALPN, WireEnvelope, WireExclusion, WireJoinRefusal, WireOffer, WireRejectReason,
    from_wire_outcome, to_wire_outcome,
};
use id_sync::federation::record_join::JoinRefusal;
use id_sync::federation::slices::b07_conflict_report::{IngestError, IngestOutcome};
use id_sync::federation::slices::b08_sync_scope::Exclusion;
use id_sync::federation::slices::b09_anti_entropy::Offer;
use id_sync::federation::slices::b32_ingest_gate::{Envelope, RejectReason};
use proptest::prelude::*;

fn arb_sig() -> impl Strategy<Value = Option<[u8; 64]>> {
    prop_oneof![
        Just(None),
        (any::<[u8; 32]>(), any::<[u8; 32]>()).prop_map(|(a, b)| {
            let mut s = [0u8; 64];
            s[..32].copy_from_slice(&a);
            s[32..].copy_from_slice(&b);
            Some(s)
        }),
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

fn arb_join_refusal() -> impl Strategy<Value = JoinRefusal> {
    prop_oneof![
        Just(JoinRefusal::BodyNotEnvelope),
        Just(JoinRefusal::BodyNotValidRecord),
        Just(JoinRefusal::EventIdMismatch),
        Just(JoinRefusal::ObjectMismatch),
        Just(JoinRefusal::SignerMismatch),
    ]
}

fn arb_reject_reason() -> impl Strategy<Value = RejectReason> {
    prop_oneof![
        Just(RejectReason::Unsigned),
        Just(RejectReason::UnknownSigner),
        ("[a-z]{1,12}", "[a-z]{1,12}")
            .prop_map(|(claimed, bound_to)| RejectReason::SignerMismatch { claimed, bound_to }),
        Just(RejectReason::InvalidSignature),
        Just(RejectReason::SemanticInvalid),
        "[a-z/]{1,16}".prop_map(|scope| RejectReason::NotAuthorized { scope }),
        Just(RejectReason::Stale),
        Just(RejectReason::FutureSkew),
        Just(RejectReason::Replay),
    ]
}

fn arb_ingest_result() -> impl Strategy<Value = Result<IngestOutcome, IngestError>> {
    prop_oneof![
        Just(Ok(IngestOutcome::Applied)),
        any::<[u8; 32]>().prop_map(|id| Ok(IngestOutcome::Conflict(id))),
        any::<[u8; 32]>().prop_map(|id| Ok(IngestOutcome::Resolved(id))),
        Just(Ok(IngestOutcome::Held)),
        arb_reject_reason().prop_map(|r| Err(IngestError::Rejected(r))),
        arb_join_refusal().prop_map(|r| Err(IngestError::JoinRefused(r))),
        Just(Err(IngestError::MalformedVersion)),
        any::<[u8; 32]>().prop_map(|id| Err(IngestError::ForeignParent(id))),
        any::<[u8; 32]>().prop_map(|key| Err(IngestError::ResolutionRequired { key })),
        any::<[u8; 32]>().prop_map(|named| Err(IngestError::NotAResolution { named })),
        Just(Err(IngestError::RedundantParents)),
    ]
}

proptest! {
    #[test]
    fn wire_envelope_converts_and_roundtrips_postcard_and_json(
        signer in "[a-z0-9_-]{1,24}",
        verifying_key in any::<[u8; 32]>(),
        signature in arb_sig(),
        scope in "[a-z0-9/_-]{1,24}",
        payload in prop::collection::vec(any::<u8>(), 0..=128),
        payload_digest in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        issued_at in any::<u64>(),
    ) {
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

        let pc = postcard::to_allocvec(&wire).expect("postcard encode WireEnvelope");
        let wire_from_pc: WireEnvelope =
            postcard::from_bytes(&pc).expect("postcard decode WireEnvelope");
        prop_assert_eq!(&wire_from_pc, &wire);

        let js = serde_json::to_string(&wire).expect("json encode WireEnvelope");
        let wire_from_js: WireEnvelope =
            serde_json::from_str(&js).expect("json decode WireEnvelope");
        prop_assert_eq!(&wire_from_js, &wire);

        let restored = Envelope::from(wire_from_pc);
        prop_assert_eq!(restored, env);
    }

    #[test]
    fn wire_envelope_rejects_malformed_signature_length_in_json(
        bad_len in (0usize..=128).prop_filter("not 64", |l| *l != 64),
    ) {
        let sig_bytes: Vec<u8> = vec![0xAB; bad_len];
        // `[0u8; 32]` cannot appear literally inside `json!` (the macro
        // parses a leading `[` as a JSON array); bind it as a value first.
        let zero32 = [0u8; 32];
        let json = serde_json::json!({
            "signer": "alice",
            "verifying_key": zero32,
            "signature": sig_bytes,
            "scope": "ns/a",
            "payload": [],
            "payload_digest": zero32,
            "event_id": zero32,
            "issued_at": 1u64
        });
        let parsed: Result<WireEnvelope, _> = serde_json::from_value(json);
        prop_assert!(parsed.is_err(), "signature len {bad_len} must be rejected");
    }

    #[test]
    fn wire_outcome_result_roundtrips_all_variants(
        result in arb_ingest_result(),
    ) {
        let wire = to_wire_outcome(&result);
        let bytes = postcard::to_allocvec(&wire).expect("postcard encode WireOutcomeResult");
        let decoded: Result<_, _> =
            postcard::from_bytes(&bytes).expect("postcard decode WireOutcomeResult");
        prop_assert_eq!(&decoded, &wire);
        let restored = from_wire_outcome(decoded);
        prop_assert_eq!(restored, result);
    }

    #[test]
    fn reject_reason_and_join_refusal_wire_bijections(
        reason in arb_reject_reason(),
        refusal in arb_join_refusal(),
        exclusion in arb_exclusion(),
    ) {
        let wr = WireRejectReason::from(&reason);
        prop_assert_eq!(RejectReason::from(wr), reason);

        let wj = WireJoinRefusal::from(&refusal);
        prop_assert_eq!(JoinRefusal::from(wj), refusal);

        let we = WireExclusion::from(&exclusion);
        prop_assert_eq!(Exclusion::from(we), exclusion);
    }

    #[test]
    fn wire_offer_roundtrips_send_withheld_and_refused(
        send in prop::collection::vec(any::<[u8; 32]>(), 0..=16),
        withheld in prop::collection::vec((any::<[u8; 32]>(), arb_exclusion()), 0..=16),
        refused_by_remote in prop::collection::vec(any::<[u8; 32]>(), 0..=16),
    ) {
        let offer = Offer {
            send,
            withheld,
            refused_by_remote,
        };
        let wire = WireOffer::from(&offer);
        let bytes = postcard::to_allocvec(&wire).expect("postcard encode WireOffer");
        let decoded: WireOffer = postcard::from_bytes(&bytes).expect("postcard decode WireOffer");
        prop_assert_eq!(&decoded, &wire);
        let restored = Offer::from(decoded);
        prop_assert_eq!(restored, offer);
        prop_assert!(!EXCHANGE_ALPN.is_empty());
        prop_assert!(EXCHANGE_ALPN.starts_with(b"/id-fed-exchange/"));
    }
}
