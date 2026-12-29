//! Property-based audit suite for `id_sync::federation::record_store` and
//! `id_sync::federation::exchange_net` (#4406, #25105).
//!
//! Covers canonical binary round-trips, payload-digest tamper rejection,
//! truncation and trailing-byte rejection, and lossless wire conversions /
//! `postcard` serialization for federation exchange frames.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::federation::exchange_net::{
    ClientTransfer, EXCHANGE_ALPN, Hello, HelloReply, ServerTransfer, WireEnvelope, WireExclusion,
    WireOffer, from_wire_outcome, to_wire_outcome,
};
use id_sync::federation::record_join::JoinRefusal;
use id_sync::federation::record_store::{
    VersionRecord, decode_envelope, decode_stored_report, encode_envelope, encode_stored_report,
};
use id_sync::federation::slices::b07_conflict_report::{
    ConflictReport, IngestError, IngestOutcome, ReportStatus, StoredReport, VersionRef,
};
use id_sync::federation::slices::b08_sync_scope::Exclusion;
use id_sync::federation::slices::b09_anti_entropy::Offer;
use id_sync::federation::slices::b32_ingest_gate::{
    Envelope, IngressPath, RejectReason, payload_digest,
};
use proptest::prelude::*;

fn arb_sig() -> impl Strategy<Value = Option<[u8; 64]>> {
    prop::option::of((any::<[u8; 32]>(), any::<[u8; 32]>()).prop_map(|(a, b)| {
        let mut out = [0_u8; 64];
        out[..32].copy_from_slice(&a);
        out[32..].copy_from_slice(&b);
        out
    }))
}

fn arb_ingress_path() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Local),
        Just(IngressPath::Loopback),
        Just(IngressPath::Internal),
        Just(IngressPath::Hosted),
        Just(IngressPath::Remote),
    ]
}

fn arb_envelope() -> impl Strategy<Value = Envelope> {
    (
        "[a-zA-Z0-9._-]{0,24}",
        any::<[u8; 32]>(),
        arb_sig(),
        "[a-z0-9:/._-]{0,24}",
        prop::collection::vec(any::<u8>(), 0..96),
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

fn arb_version_ref() -> impl Strategy<Value = VersionRef> {
    (
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
        prop::collection::vec(any::<[u8; 32]>(), 0..3),
        prop::option::of(any::<[u8; 32]>()),
        "[a-z0-9_-]{1,16}",
        any::<[u8; 32]>(),
        arb_ingress_path(),
        "[a-z0-9_-]{1,16}",
        "[a-z0-9:/_-]{1,16}",
        any::<u64>(),
        any::<[u8; 32]>(),
        any::<u64>(),
    )
        .prop_map(
            |(
                event_id,
                object_id,
                parents,
                resolves,
                signer,
                verifying_key,
                path,
                source,
                scope,
                issued_at,
                body_digest,
                body_len,
            )| VersionRef {
                event_id,
                object_id,
                parents,
                resolves,
                signer,
                verifying_key,
                path,
                source,
                scope,
                issued_at,
                body_digest,
                body_len,
            },
        )
}

fn arb_report_status() -> impl Strategy<Value = ReportStatus> {
    prop_oneof![
        Just(ReportStatus::Open),
        (any::<[u8; 32]>(), any::<u64>()).prop_map(|(by, at)| ReportStatus::Resolved { by, at }),
        any::<[u8; 32]>().prop_map(|by| ReportStatus::Superseded { by }),
    ]
}

fn arb_stored_report() -> impl Strategy<Value = StoredReport> {
    (
        any::<[u8; 32]>(),
        prop::collection::vec(arb_version_ref(), 0..3),
        prop::collection::vec(any::<[u8; 32]>(), 0..3),
        prop::collection::vec("[a-z0-9:/_-]{1,16}", 0..3),
        any::<[u8; 32]>(),
        any::<u64>(),
        any::<u64>(),
        prop::option::of(any::<[u8; 32]>()),
        arb_report_status(),
    )
        .prop_map(
            |(
                object_id,
                versions,
                base,
                scopes,
                policy_digest,
                detected_at,
                expires_at,
                supersedes,
                status,
            )| StoredReport {
                report: ConflictReport {
                    object_id,
                    versions,
                    base,
                    scopes,
                    policy_digest,
                    detected_at,
                    expires_at,
                    supersedes,
                },
                status,
            },
        )
}

fn arb_reject_reason() -> impl Strategy<Value = RejectReason> {
    prop_oneof![
        Just(RejectReason::Unsigned),
        Just(RejectReason::UnknownSigner),
        ("[a-z0-9_-]{1,16}", "[a-z0-9_-]{1,16}")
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
    fn record_store_envelope_codec_round_trips_and_rejects_truncation_or_trailing_bytes(
        env in arb_envelope(),
        extra_byte in any::<u8>(),
    ) {
        let encoded = encode_envelope(&env);
        let encoded_again = encode_envelope(&env);
        prop_assert_eq!(&encoded, &encoded_again);

        let decoded = decode_envelope(&encoded).unwrap();
        prop_assert_eq!(decoded, env);

        // Trailing garbage must fail closed.
        let mut with_trailing = encoded.clone();
        with_trailing.push(extra_byte);
        prop_assert!(decode_envelope(&with_trailing).is_err());

        // Any proper prefix truncation must fail closed.
        let mut truncated = encoded;
        truncated.pop();
        prop_assert!(decode_envelope(&truncated).is_err());
    }

    #[test]
    fn record_store_decode_envelope_rejects_mismatched_payload_digest(
        mut env in arb_envelope(),
        flip_mask in 1_u8..=u8::MAX,
    ) {
        env.payload_digest[0] ^= flip_mask;
        let encoded = encode_envelope(&env);
        prop_assert!(decode_envelope(&encoded).is_err());
    }

    #[test]
    fn version_record_codec_round_trips_across_all_ingress_paths(
        envelope in arb_envelope(),
        path in arb_ingress_path(),
        source in "[a-zA-Z0-9._:/-]{0,32}",
        admitted_at in any::<u64>(),
    ) {
        let rec = VersionRecord {
            envelope,
            path,
            source,
            admitted_at,
        };
        let bytes = rec.encode();
        let decoded = VersionRecord::decode(&bytes).unwrap();
        prop_assert_eq!(decoded, rec);

        // Flipping the first domain byte must fail decode.
        let mut corrupted = bytes;
        corrupted[0] ^= 0xFF;
        prop_assert!(VersionRecord::decode(&corrupted).is_err());
    }

    #[test]
    fn stored_report_codec_round_trips_across_all_statuses(
        stored in arb_stored_report(),
    ) {
        let bytes = encode_stored_report(&stored);
        let decoded = decode_stored_report(&bytes).unwrap();
        prop_assert_eq!(decoded, stored);

        let mut truncated = bytes;
        truncated.pop();
        prop_assert!(decode_stored_report(&truncated).is_err());
    }

    #[test]
    fn exchange_net_wire_envelope_bijection_and_postcard_round_trip(
        env in arb_envelope(),
    ) {
        let wire = WireEnvelope::from(&env);
        let serialized = postcard::to_allocvec(&wire).unwrap();
        let deserialized: WireEnvelope = postcard::from_bytes(&serialized).unwrap();
        prop_assert_eq!(&deserialized, &wire);
        let back = Envelope::from(deserialized);
        prop_assert_eq!(back, env);
    }

    #[test]
    fn exchange_net_outcome_and_error_bijection_and_postcard_round_trip(
        result in arb_ingest_result(),
    ) {
        let wire = to_wire_outcome(&result);
        let bytes = postcard::to_allocvec(&wire).unwrap();
        let wire_back = postcard::from_bytes(&bytes).unwrap();
        prop_assert_eq!(&wire_back, &wire);
        let back = from_wire_outcome(wire_back);
        prop_assert_eq!(back, result);
    }

    #[test]
    fn exchange_net_offer_and_frames_round_trip_via_postcard(
        send in prop::collection::vec(any::<[u8; 32]>(), 0..4),
        withheld in prop::collection::vec((any::<[u8; 32]>(), arb_exclusion()), 0..4),
        refused_by_remote in prop::collection::vec(any::<[u8; 32]>(), 0..4),
        name in "[a-z0-9_-]{1,16}",
        scope in "[a-z0-9:/_-]{1,16}",
        trust_domain in "[a-z0-9._-]{1,16}",
        capacity in 0_usize..=10_000_usize,
        retention in prop::option::of(any::<u64>()),
        now in any::<u64>(),
        env in arb_envelope(),
        outcome in arb_ingest_result(),
    ) {
        let offer = Offer {
            send,
            withheld,
            refused_by_remote,
        };
        let wire_offer = WireOffer::from(&offer);
        let back_offer = Offer::from(wire_offer.clone());
        prop_assert_eq!(back_offer, offer);

        let hello = Hello {
            name: name.clone(),
            scope,
            trust_domain,
            capacity,
            retention,
            now,
            summary: vec![(env.event_id, env.payload_digest)],
            refused: vec![env.event_id],
        };
        let hello_bytes = postcard::to_allocvec(&hello).unwrap();
        let hello_back: Hello = postcard::from_bytes(&hello_bytes).unwrap();
        prop_assert_eq!(hello_back, hello);

        let reply = HelloReply {
            name,
            summary: vec![(env.event_id, env.payload_digest)],
            refused: Vec::new(),
            ids: vec![(env.event_id, vec![env.payload_digest])],
        };
        let reply_bytes = postcard::to_allocvec(&reply).unwrap();
        let reply_back: HelloReply = postcard::from_bytes(&reply_bytes).unwrap();
        prop_assert_eq!(reply_back, reply);

        let wire_env = WireEnvelope::from(&env);
        let client_tx = ClientTransfer {
            ids: vec![(env.event_id, vec![env.event_id])],
            versions: vec![wire_env.clone()],
        };
        let client_bytes = postcard::to_allocvec(&client_tx).unwrap();
        let client_back: ClientTransfer = postcard::from_bytes(&client_bytes).unwrap();
        prop_assert_eq!(client_back, client_tx);

        let server_tx = ServerTransfer {
            outcomes: vec![(env.event_id, to_wire_outcome(&outcome))],
            offer: wire_offer,
            versions: vec![wire_env],
        };
        let server_bytes = postcard::to_allocvec(&server_tx).unwrap();
        let server_back: ServerTransfer = postcard::from_bytes(&server_bytes).unwrap();
        prop_assert_eq!(server_back, server_tx);
    }
}

#[test]
fn exchange_net_constants_and_exclusion_variants_are_bijective() {
    assert_eq!(EXCHANGE_ALPN, b"/id-fed-exchange/1");
    for ex in [
        Exclusion::OutsideScope,
        Exclusion::TenantBoundary,
        Exclusion::NotAuthorized,
        Exclusion::DeletedByPolicy,
        Exclusion::ExpiredRetention,
    ] {
        let wire = WireExclusion::from(&ex);
        let back = Exclusion::from(wire);
        assert_eq!(back, ex);
    }
}
