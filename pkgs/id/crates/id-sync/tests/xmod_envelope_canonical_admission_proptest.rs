#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based invariants for `envelope`,
//! `canonical_envelope`, and `wire_frame` carrier/admission boundaries.

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    Admission, AdmissionError, Admitted, AudienceV1, BodyKindV1, CanonicalEnvelopeV1,
    CanonicalIngress, CapabilityChainV1, ENV_VERSION, EnvelopeError, EnvelopeFieldsV1,
    IngressOutcome, JournalLinkV1, PayloadV1, ReplyRouteV1, bind_reply_route, check_carrier_floor,
    open_frame,
};
use id_sync::envelope::{Envelope, EnvelopeKind, FRIEND_ENVELOPE_DOMAIN};
use id_sync::wire_frame::{
    FrameKind, FrameV1, SCHEMA_MAJOR,
    carrier::{CarrierClass, wrap},
};
use proptest::prelude::*;

fn hex_of(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn base_frame(sender: [u8; 32], seq: u64, ts: u64) -> FrameV1 {
    FrameV1 {
        major: SCHEMA_MAJOR,
        minor: 0,
        kind: FrameKind::Direct.wire(),
        flags: 0,
        sender,
        recipient: None,
        stream_id: 1,
        sequence: seq,
        timestamp_ms: ts,
        extensions: Vec::new(),
        payload: Vec::new(),
    }
}

fn make_chain(
    root_key: &SigningKey,
    delegate_key: &SigningKey,
    root_exp: u64,
    del_exp: u64,
) -> CapabilityChainV1 {
    let mut chain = CapabilityChainV1 {
        root_issuer: root_key.verifying_key().to_bytes(),
        root_scope: vec!["sync.read".to_owned(), "sync.write".to_owned()],
        root_expires_at_ms: root_exp,
        links: Vec::new(),
    };
    chain
        .delegate(
            root_key,
            delegate_key.verifying_key().to_bytes(),
            vec!["sync.write".to_owned()],
            del_exp,
        )
        .unwrap();
    chain
}

proptest! {
    #[test]
    fn prop_friend_envelope_sign_verify_and_sender_binding(
        sender_seed in 1_u8..120,
        other_seed in 121_u8..240,
        is_accept in any::<bool>(),
        audience in "[a-z0-9_-]{1,16}",
        at in 1_u64..10_000_000,
    ) {
        prop_assert_eq!(FRIEND_ENVELOPE_DOMAIN, "id/friend-envelope");

        let sender_key = SigningKey::from_bytes(&[sender_seed; 32]);
        let other_key = SigningKey::from_bytes(&[other_seed; 32]);
        let from_hex = hex_of(&sender_key.verifying_key().to_bytes());
        let other_hex = hex_of(&other_key.verifying_key().to_bytes());
        let kind = if is_accept {
            EnvelopeKind::FriendAccept
        } else {
            EnvelopeKind::FriendRequest
        };
        let req_id = is_accept.then_some("req-0001");

        // Signing with mismatched `from` must be refused at sign time.
        prop_assert!(
            Envelope::signed(&sender_key, kind, &other_hex, &other_hex, &audience, req_id, at)
                .is_err()
        );

        let mut env =
            Envelope::signed(&sender_key, kind, &from_hex, &other_hex, &audience, req_id, at)
                .unwrap();
        prop_assert!(env.verify().is_ok());

        // Tampering with audience invalidates the Ed25519 signature.
        env.audience.push('x');
        prop_assert!(env.verify().is_err());
    }

    #[test]
    fn prop_canonical_envelope_reply_route_and_frame_binding(
        key_seed in 1_u8..200,
        addr_bytes in prop::collection::vec(any::<u8>(), 1..32),
        use_https_sse in any::<bool>(),
        min_tier in 0_u8..=2,
        env_id in any::<[u8; 16]>(),
    ) {
        let key = SigningKey::from_bytes(&[key_seed; 32]);
        let issuer = key.verifying_key().to_bytes();
        let adapter = if use_https_sse { "https-sse" } else { "wss" };

        let route = ReplyRouteV1 {
            adapter: adapter.to_owned(),
            address: addr_bytes,
            min_security_tier: min_tier,
            correlation: Some(vec![1, 2, 3]),
        };
        let route_hash = route.hash().unwrap();

        let fields = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id: env_id,
            issuer,
            audience: AudienceV1::World([7; 32]),
            reply_route_hash: Some(route_hash),
            capability_proof: CapabilityChainV1 {
                root_issuer: issuer,
                root_scope: vec!["world.act".to_owned()],
                root_expires_at_ms: 0,
                links: Vec::new(),
            },
            body_kind: BodyKindV1::WorldAction,
            journal_link: None,
            not_before_ms: 0,
            expires_at_ms: 0,
            replay_nonce: 1,
            payload: PayloadV1::Inline(vec![42, 43]),
        };
        let env = fields.sign(&key).unwrap();
        let frame_bytes = env.to_frame(base_frame(issuer, 1, 1000), Some(&route)).unwrap();
        let (opened, opened_route) = open_frame(&frame_bytes).unwrap();
        prop_assert_eq!(opened, env.clone());
        prop_assert_eq!(opened_route, Some(route.clone()));

        // Omitting the committed route in to_frame must fail with ReplyRoute.
        let missing = env.to_frame(base_frame(issuer, 1, 1000), None);
        prop_assert!(matches!(missing, Err(EnvelopeError::ReplyRoute(_))));

        // Binding a frame whose extension is missing must also fail with ReplyRoute.
        let empty_frame = base_frame(issuer, 1, 1000);
        prop_assert!(matches!(
            bind_reply_route(&env, &empty_frame),
            Err(EnvelopeError::ReplyRoute(_))
        ));
    }

    #[test]
    fn prop_capability_delegation_chain_and_admission_monotonicity(
        root_seed in 1_u8..100,
        del_seed in 101_u8..200,
        not_before in 100_u64..500,
        env_ttl in 50_u64..300,
        del_ttl in 50_u64..300,
        nonce1 in 1_u64..1000,
        nonce_delta in 1_u64..100,
    ) {
        let root_key = SigningKey::from_bytes(&[root_seed; 32]);
        let del_key = SigningKey::from_bytes(&[del_seed; 32]);
        let env_exp = not_before + env_ttl;
        let del_exp = not_before + del_ttl;
        let earliest = env_exp.min(del_exp);

        let chain = make_chain(&root_key, &del_key, env_exp + 500, del_exp);
        prop_assert!(chain.verify().is_ok());
        let cap_ids = chain.cap_ids().unwrap();
        prop_assert_eq!(cap_ids.len(), 2);

        let mk_env = |env_id: [u8; 16], nonce: u64, payload_byte: u8| -> CanonicalEnvelopeV1 {
            EnvelopeFieldsV1 {
                env_version: ENV_VERSION,
                envelope_id: env_id,
                issuer: del_key.verifying_key().to_bytes(),
                audience: AudienceV1::GraphNamespace("ns-test".to_owned()),
                reply_route_hash: None,
                capability_proof: chain.clone(),
                body_kind: BodyKindV1::WorldAction,
                journal_link: None,
                not_before_ms: not_before,
                expires_at_ms: env_exp,
                replay_nonce: nonce,
                payload: PayloadV1::Inline(vec![payload_byte]),
            }
            .sign(&del_key)
            .unwrap()
        };

        let env1 = mk_env([1; 16], nonce1, 10);
        let mut admission = Admission::new();

        // Before not_before_ms -> NotYetValid.
        prop_assert_eq!(
            admission.admit(&env1, not_before - 1, |_| false),
            Err(AdmissionError::NotYetValid(not_before))
        );
        // After earliest expiry -> Expired.
        prop_assert_eq!(
            admission.admit(&env1, earliest + 1, |_| false),
            Err(AdmissionError::Expired(earliest))
        );
        // Revoked capability -> Revoked.
        let revoked_cap = cap_ids[1];
        prop_assert_eq!(
            admission.admit(&env1, not_before, |c| *c == revoked_cap),
            Err(AdmissionError::Revoked(revoked_cap))
        );

        // Fresh admission succeeds; identical replay returns Duplicate.
        prop_assert_eq!(
            admission.admit(&env1, not_before, |_| false),
            Ok(Admitted::Fresh)
        );
        prop_assert_eq!(
            admission.admit(&env1, not_before, |_| false),
            Ok(Admitted::Duplicate)
        );

        // Reusing envelope_id with different payload -> Conflict.
        let conflict_env = mk_env([1; 16], nonce1 + nonce_delta, 11);
        prop_assert_eq!(
            admission.admit(&conflict_env, not_before, |_| false),
            Err(AdmissionError::Conflict)
        );

        // Stale nonce with fresh envelope_id -> StaleNonce.
        let stale_env = mk_env([2; 16], nonce1, 12);
        prop_assert_eq!(
            admission.admit(&stale_env, not_before, |_| false),
            Err(AdmissionError::StaleNonce {
                nonce: nonce1,
                last: nonce1,
            })
        );

        // Higher nonce with fresh envelope_id -> Fresh.
        let next_env = mk_env([3; 16], nonce1 + nonce_delta, 13);
        prop_assert_eq!(
            admission.admit(&next_env, not_before, |_| false),
            Ok(Admitted::Fresh)
        );
    }

    #[test]
    fn prop_canonical_ingress_journal_gap_buffering_and_carrier_floor(
        key_seed in 1_u8..200,
        start_seed in 1_u8..200,
    ) {
        // Carrier floor check: wss is tier 2; requiring tier 3 fails unless payload_encrypted is true.
        prop_assert!(matches!(
            check_carrier_floor("wss", 3, false),
            Err(EnvelopeError::CarrierDowngrade {
                tier: 2,
                required: 3,
                ..
            })
        ), "expected CarrierDowngrade");
        prop_assert_eq!(check_carrier_floor("wss", 3, true), Ok(3));

        let key = SigningKey::from_bytes(&[key_seed; 32]);
        let issuer = key.verifying_key().to_bytes();
        let start_id = [start_seed; 32];

        let mk_journal = |seq: u64, prev_hash: [u8; 32], id_b: u8| -> CanonicalEnvelopeV1 {
            EnvelopeFieldsV1 {
                env_version: ENV_VERSION,
                envelope_id: [id_b; 16],
                issuer,
                audience: AudienceV1::Node(issuer),
                reply_route_hash: None,
                capability_proof: CapabilityChainV1 {
                    root_issuer: issuer,
                    root_scope: vec!["journal.append".to_owned()],
                    root_expires_at_ms: 0,
                    links: Vec::new(),
                },
                body_kind: BodyKindV1::JournalAppend,
                journal_link: Some(JournalLinkV1 {
                    start_id,
                    prev_hash,
                    seq,
                }),
                not_before_ms: 0,
                expires_at_ms: 0,
                replay_nonce: 0,
                payload: PayloadV1::Inline(vec![id_b]),
            }
            .sign(&key)
            .unwrap()
        };

        let e0 = mk_journal(0, [0; 32], 10);
        let h0 = e0.content_hash().unwrap();
        let e1 = mk_journal(1, h0, 11);
        let h1 = e1.content_hash().unwrap();
        let e2 = mk_journal(2, h1, 12);

        let u0 = wrap(CarrierClass::Message, &e0.to_frame(base_frame(issuer, 0, 100), None).unwrap()).unwrap();
        let u1 = wrap(CarrierClass::Message, &e1.to_frame(base_frame(issuer, 1, 101), None).unwrap()).unwrap();
        let u2 = wrap(CarrierClass::Message, &e2.to_frame(base_frame(issuer, 2, 102), None).unwrap()).unwrap();

        let mut ingress = CanonicalIngress::new(8);
        // Deliver out of order: seq 2, then seq 1, then seq 0.
        prop_assert_eq!(
            ingress.receive("wss", 2, &u2, 200, |_| false).unwrap(),
            IngressOutcome::Buffered { waiting: 1 }
        );
        prop_assert_eq!(
            ingress.receive("wss", 2, &u1, 200, |_| false).unwrap(),
            IngressOutcome::Buffered { waiting: 2 }
        );
        prop_assert_eq!(
            ingress.receive("wss", 2, &u0, 200, |_| false).unwrap(),
            IngressOutcome::Admitted(vec![Admitted::Fresh, Admitted::Fresh, Admitted::Fresh])
        );
    }
}
