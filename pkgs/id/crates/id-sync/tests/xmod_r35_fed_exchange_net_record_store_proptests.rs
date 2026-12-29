//! Property-based tests for `federation::exchange_net` and `federation::record_store` (`id-sync`).
//!
//! Run 35 (2026-12-23T17:03:28Z / 2026-12-23T11:03:28-06:00, Rank 2 `1519160a5f359b3a`).
//! Refs #4406.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::federation::exchange_net::{
    EXCHANGE_ALPN, Hello, HelloReply, WireEnvelope, WireError, WireExclusion, WireJoinRefusal,
    WireOffer, WireOutcome, WireRejectReason, from_wire_outcome, to_wire_outcome,
};
use id_sync::federation::record_store::{
    RecordStoreError, VersionRecord, decode_envelope, encode_envelope,
};
use id_sync::federation::slices::b32_ingest_gate::{Envelope, IngressPath, payload_digest};
use proptest::prelude::*;

fn arb_ingress_path() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Remote),
        Just(IngressPath::Remote),
        Just(IngressPath::Remote),
        Just(IngressPath::Remote),
        Just(IngressPath::Internal),
    ]
}

fn arb_envelope() -> impl Strategy<Value = Envelope> {
    (
        "[a-z0-9_-]{1,20}",
        any::<[u8; 32]>(),
        prop::option::of(any::<[u8; 64]>()),
        "[a-z0-9/_-]{1,24}",
        prop::collection::vec(any::<u8>(), 0..128),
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `WireEnvelope` <-> `Envelope` conversion and postcard wire serialization are exact
    /// bijections, preserving `Option<[u8; 64]>` signatures and payload bytes.
    #[test]
    fn wire_envelope_conversion_and_postcard_roundtrip(env in arb_envelope()) {
        prop_assert_eq!(EXCHANGE_ALPN, b"/id-fed-exchange/1");
        let wire = WireEnvelope::from(&env);
        let bytes = postcard::to_allocvec(&wire).unwrap();
        let decoded_wire: WireEnvelope = postcard::from_bytes(&bytes).unwrap();
        prop_assert_eq!(&decoded_wire, &wire);
        let roundtripped = Envelope::from(decoded_wire);
        prop_assert_eq!(roundtripped, env);
    }

    /// `record_store::{encode_envelope, decode_envelope}` and `VersionRecord::{encode, decode}`
    /// round-trip identically and reject truncated or trailing-byte inputs.
    #[test]
    fn record_store_envelope_and_version_record_roundtrip_and_bounds(
        env in arb_envelope(),
        path in arb_ingress_path(),
        source in "[a-z0-9_-]{1,20}",
        admitted_at in any::<u64>(),
        extra in prop::collection::vec(any::<u8>(), 1..12),
    ) {
        let env_bytes = encode_envelope(&env);
        let dec_env = decode_envelope(&env_bytes).unwrap();
        prop_assert_eq!(&dec_env, &env);

        // Truncated envelope bytes must fail with RecordStoreError::Decode.
        if !env_bytes.is_empty() {
            let cut = env_bytes.len() - 1;
            prop_assert!(matches!(
                decode_envelope(&env_bytes[..cut]),
                Err(RecordStoreError::Decode(_))
            ));
        }

        // Trailing bytes must fail with RecordStoreError::Decode.
        let mut with_extra = env_bytes;
        with_extra.extend_from_slice(&extra);
        prop_assert!(matches!(
            decode_envelope(&with_extra),
            Err(RecordStoreError::Decode(_))
        ));

        let rec = VersionRecord {
            envelope: env,
            path,
            source,
            admitted_at,
        };
        let rec_bytes = rec.encode();
        let dec_rec = VersionRecord::decode(&rec_bytes).unwrap();
        prop_assert_eq!(dec_rec.envelope, rec.envelope);
        prop_assert_eq!(dec_rec.path, rec.path);
        prop_assert_eq!(dec_rec.source, rec.source);
        prop_assert_eq!(dec_rec.admitted_at, rec.admitted_at);

        let cut_rec = rec_bytes.len().saturating_sub(1);
        prop_assert!(matches!(
            VersionRecord::decode(&rec_bytes[..cut_rec]),
            Err(RecordStoreError::Decode(_))
        ));
    }

    /// `to_wire_outcome` / `from_wire_outcome` round-trip every `WireOutcome`,
    /// `WireRejectReason`, `WireJoinRefusal`, and `WireError` variant through postcard.
    #[test]
    fn wire_outcome_and_error_roundtrip(
        report_id in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        claimed in "[a-z]{1,12}",
        bound_to in "[a-z]{1,12}",
        scope in "[a-z/]{1,16}",
        variant in 0_u8..16_u8,
    ) {
        let wire_res: Result<WireOutcome, WireError> = match variant {
            0 => Ok(WireOutcome::Applied),
            1 => Ok(WireOutcome::Conflict(report_id)),
            2 => Ok(WireOutcome::Resolved(report_id)),
            3 => Ok(WireOutcome::Held),
            4 => Err(WireError::Rejected(WireRejectReason::Unsigned)),
            5 => Err(WireError::Rejected(WireRejectReason::UnknownSigner)),
            6 => Err(WireError::Rejected(WireRejectReason::SignerMismatch { claimed, bound_to })),
            7 => Err(WireError::Rejected(WireRejectReason::InvalidSignature)),
            8 => Err(WireError::Rejected(WireRejectReason::SemanticInvalid)),
            9 => Err(WireError::Rejected(WireRejectReason::NotAuthorized { scope })),
            10 => Err(WireError::Rejected(WireRejectReason::Stale)),
            11 => Err(WireError::Rejected(WireRejectReason::FutureSkew)),
            12 => Err(WireError::Rejected(WireRejectReason::Replay)),
            13 => Err(WireError::JoinRefused(WireJoinRefusal::EventIdMismatch)),
            14 => Err(WireError::ForeignParent(event_id)),
            _ => Err(WireError::RedundantParents),
        };
        let encoded = postcard::to_allocvec(&wire_res).unwrap();
        let decoded: Result<WireOutcome, WireError> = postcard::from_bytes(&encoded).unwrap();
        prop_assert_eq!(&decoded, &wire_res);

        let domain = from_wire_outcome(decoded);
        let back = to_wire_outcome(&domain);
        prop_assert_eq!(back, wire_res);
    }

    /// `Hello`, `HelloReply`, and `WireOffer` postcard serialization round-trips cleanly.
    #[test]
    fn exchange_net_handshake_and_offer_postcard_roundtrip(
        name in "[a-z0-9_-]{1,16}",
        scope in "[a-z0-9/_-]{1,16}",
        trust_domain in "[a-z0-9_-]{1,16}",
        capacity in 1_usize..4096_usize,
        retention in prop::option::of(1_u64..100_000_u64),
        now in any::<u64>(),
        obj_id in any::<[u8; 32]>(),
        digest in any::<[u8; 32]>(),
        ev_a in any::<[u8; 32]>(),
        ev_b in any::<[u8; 32]>(),
    ) {
        let hello = Hello {
            name: name.clone(),
            scope,
            trust_domain,
            capacity,
            retention,
            now,
            summary: vec![(obj_id, digest)],
            refused: vec![ev_a],
        };
        let h_bytes = postcard::to_allocvec(&hello).unwrap();
        let h_dec: Hello = postcard::from_bytes(&h_bytes).unwrap();
        prop_assert_eq!(h_dec.name, hello.name);
        prop_assert_eq!(h_dec.scope, hello.scope);
        prop_assert_eq!(h_dec.capacity, hello.capacity);
        prop_assert_eq!(h_dec.summary, hello.summary);

        let reply = HelloReply {
            name,
            summary: vec![(obj_id, digest)],
            refused: vec![ev_b],
            ids: vec![(obj_id, vec![ev_a, ev_b])],
        };
        let r_bytes = postcard::to_allocvec(&reply).unwrap();
        let r_dec: HelloReply = postcard::from_bytes(&r_bytes).unwrap();
        prop_assert_eq!(r_dec.ids, reply.ids);

        let offer = WireOffer {
            send: vec![ev_a],
            withheld: vec![(ev_b, WireExclusion::ExpiredRetention)],
            refused_by_remote: vec![],
        };
        let o_bytes = postcard::to_allocvec(&offer).unwrap();
        let o_dec: WireOffer = postcard::from_bytes(&o_bytes).unwrap();
        prop_assert_eq!(o_dec.send, offer.send);
        prop_assert_eq!(o_dec.withheld, offer.withheld);
    }
}
