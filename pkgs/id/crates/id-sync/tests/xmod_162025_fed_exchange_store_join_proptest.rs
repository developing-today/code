//! Cross-module property-based tests for `federation::exchange_net`,
//! `federation::record_store`, and `federation::record_join` (run 20261223-162025).
//!
//! Verifies lossless Envelope <-> WireEnvelope <-> postcard <-> record_store
//! encode/decode round-trips, VersionRecord encode/decode fidelity and
//! truncation fail-closed handling, WireJoinRefusal <-> JoinRefusal bijection,
//! and record_join fail-closed admission invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::federation::exchange_net::{
    EXCHANGE_ALPN, WireEnvelope, WireJoinRefusal, WireRejectReason,
};
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use id_sync::federation::record_store::{VersionRecord, decode_envelope, encode_envelope};
use id_sync::federation::slices::b32_ingest_gate::{
    Envelope, IngressPath, RejectReason, sign_envelope,
};
use proptest::prelude::*;

fn arb_ingress_path() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Local),
        Just(IngressPath::Loopback),
        Just(IngressPath::Internal),
        Just(IngressPath::Hosted),
        Just(IngressPath::Remote),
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_envelope_wire_and_record_store_roundtrip(
        signer_seed in any::<[u8; 32]>(),
        signer_name in "[a-z0-9_-]{1,16}",
        scope in "[a-z0-9/._-]{1,16}",
        payload in prop::collection::vec(any::<u8>(), 0..128),
        event_id in any::<[u8; 32]>(),
        issued_at in 0_u64..10_000_000,
        path in arb_ingress_path(),
        source in "[a-z0-9_-]{1,16}",
        admitted_at in 0_u64..10_000_000,
    ) {
        prop_assert_eq!(EXCHANGE_ALPN, b"/id-fed-exchange/1");

        let sk = SigningKey::from_bytes(&signer_seed);
        let env = sign_envelope(&sk, &signer_name, &scope, &payload, event_id, issued_at);

        // Envelope -> WireEnvelope -> postcard -> WireEnvelope -> Envelope
        let wire = WireEnvelope::from(&env);
        let wire_bytes = postcard::to_allocvec(&wire).unwrap();
        let wire_back: WireEnvelope = postcard::from_bytes(&wire_bytes).unwrap();
        let env_from_wire = Envelope::from(wire_back);
        prop_assert_eq!(&env_from_wire, &env);

        // Envelope -> record_store::encode_envelope -> decode_envelope
        let stored_bytes = encode_envelope(&env);
        let decoded_env = decode_envelope(&stored_bytes).unwrap();
        prop_assert_eq!(&decoded_env, &env);

        // Truncated envelope bytes must fail closed.
        if !stored_bytes.is_empty() {
            let cut = stored_bytes.len() / 2;
            prop_assert!(decode_envelope(&stored_bytes[..cut]).is_err());
        }

        // VersionRecord encode/decode round-trip + truncation fail-closed.
        let vr = VersionRecord {
            envelope: env,
            path,
            source,
            admitted_at,
        };
        let vr_bytes = vr.encode();
        let vr_back = VersionRecord::decode(&vr_bytes).unwrap();
        prop_assert_eq!(vr_back.envelope, vr.envelope);
        prop_assert_eq!(vr_back.path, vr.path);
        prop_assert_eq!(vr_back.source, vr.source);
        prop_assert_eq!(vr_back.admitted_at, vr.admitted_at);
        if !vr_bytes.is_empty() {
            prop_assert!(VersionRecord::decode(&vr_bytes[..vr_bytes.len() - 1]).is_err());
        }
    }

    #[test]
    fn prop_wire_join_refusal_and_reject_reason_bijection(
        refusal in arb_join_refusal(),
        claimed in "[a-z]{1,10}",
        bound_to in "[a-z]{1,10}",
        scope in "[a-z]{1,10}",
    ) {
        let wire_refusal = WireJoinRefusal::from(&refusal);
        let bytes = postcard::to_allocvec(&wire_refusal).unwrap();
        let wire_back: WireJoinRefusal = postcard::from_bytes(&bytes).unwrap();
        prop_assert_eq!(JoinRefusal::from(wire_back), refusal);

        let reasons = vec![
            RejectReason::Unsigned,
            RejectReason::UnknownSigner,
            RejectReason::SignerMismatch {
                claimed,
                bound_to,
            },
            RejectReason::InvalidSignature,
            RejectReason::SemanticInvalid,
            RejectReason::NotAuthorized { scope },
            RejectReason::Stale,
            RejectReason::FutureSkew,
            RejectReason::Replay,
        ];
        for r in reasons {
            let w = WireRejectReason::from(&r);
            let b = postcard::to_allocvec(&w).unwrap();
            let wb: WireRejectReason = postcard::from_bytes(&b).unwrap();
            prop_assert_eq!(RejectReason::from(wb), r);
        }
    }

    #[test]
    fn prop_record_join_arbitrary_bytes_fail_closed(
        body in prop::collection::vec(any::<u8>(), 0..96),
        verifying_key in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
    ) {
        let digest = *blake3::hash(&body).as_bytes();
        // Matching BLAKE3 digest claims the join.
        prop_assert!(is_joined_record(&digest, &body));

        // Mismatched event_id always fails with EventIdMismatch.
        let mut wrong_id = digest;
        wrong_id[0] ^= 0x01;
        prop_assert_eq!(
            check_join(&wrong_id, &verifying_key, &object_id, &body),
            Err(JoinRefusal::EventIdMismatch)
        );

        // Random non-envelope body with matching digest fails closed (never Ok).
        let res = check_join(&digest, &verifying_key, &object_id, &body);
        prop_assert!(res.is_err());
    }
}
