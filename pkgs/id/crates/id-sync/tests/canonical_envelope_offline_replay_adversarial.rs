//! Defensive offline-replay adversarial verification tests for
//! `id_sync::canonical_envelope` (Refs #21548, #5808).
//!
//! Exercises exact canonical postcard decoding, version/signature/delegation-chain
//! fail-closed verification, receipt-time `Admission` validity windows, capability
//! revocation, duplicate vs. conflicting `envelope_id` reuse, stale replay nonces,
//! Track B journal gap/fork/conflict detection, and `ReplyRouteV1` binding and
//! carrier security-tier floor enforcement.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    Admission, AdmissionError, Admitted, AudienceV1, BodyKindV1, CanonicalEnvelopeV1,
    CapabilityChainV1, ENV_VERSION, EXT_REPLY_ROUTE, EnvelopeError, EnvelopeFieldsV1,
    JournalLinkV1, PayloadV1, ReplyRouteV1, bind_reply_route, check_reply_route_floor,
};
use id_sync::wire_frame::{FrameV1, SCHEMA_MAJOR};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn root_chain(root: &SigningKey, scopes: &[&str], expires_at_ms: u64) -> CapabilityChainV1 {
    CapabilityChainV1 {
        root_issuer: root.verifying_key().to_bytes(),
        root_scope: scopes.iter().map(|s| (*s).to_owned()).collect(),
        root_expires_at_ms: expires_at_ms,
        links: Vec::new(),
    }
}

fn make_fields(
    issuer: &SigningKey,
    chain: CapabilityChainV1,
    envelope_id: [u8; 16],
    replay_nonce: u64,
    journal_link: Option<JournalLinkV1>,
    payload: Vec<u8>,
) -> EnvelopeFieldsV1 {
    EnvelopeFieldsV1 {
        env_version: ENV_VERSION,
        envelope_id,
        issuer: issuer.verifying_key().to_bytes(),
        audience: AudienceV1::World([0xAA; 32]),
        reply_route_hash: None,
        capability_proof: chain,
        body_kind: if journal_link.is_some() {
            BodyKindV1::JournalAppend
        } else {
            BodyKindV1::WorldAction
        },
        journal_link,
        not_before_ms: 1_000,
        expires_at_ms: 10_000,
        replay_nonce,
        payload: PayloadV1::Inline(payload),
    }
}

#[test]
fn offline_replay_envelope_decode_signature_version_and_delegation_attenuation() {
    let root = signing_key(1);
    let delegate = signing_key(2);

    // Valid delegated chain narrowing scope and expiry verifies cleanly.
    let mut chain = root_chain(&root, &["read", "write"], 10_000);
    chain
        .delegate(
            &root,
            delegate.verifying_key().to_bytes(),
            vec!["read".to_owned()],
            9_000,
        )
        .unwrap();
    let fields = make_fields(&delegate, chain, [0x01; 16], 1, None, b"hello".to_vec());
    let env = fields.sign(&delegate).unwrap();
    assert!(env.verify().is_ok());

    // Exact canonical decode round-trips; trailing byte and truncation fail closed.
    let wire = env.encode().unwrap();
    assert_eq!(CanonicalEnvelopeV1::decode(&wire).unwrap(), env);
    let mut with_trailing = wire.clone();
    with_trailing.push(0x00);
    assert!(matches!(
        CanonicalEnvelopeV1::decode(&with_trailing),
        Err(EnvelopeError::Malformed(_))
    ));
    assert!(matches!(
        CanonicalEnvelopeV1::decode(&wire[..wire.len() - 1]),
        Err(EnvelopeError::Malformed(_))
    ));

    // Single-bit signature tamper and post-signature payload mutation fail closed.
    let mut bad_sig = env.clone();
    bad_sig.signature.0[0] ^= 0x01;
    assert!(matches!(bad_sig.verify(), Err(EnvelopeError::BadSignature)));

    let mut bad_payload = env.clone();
    bad_payload.fields.payload = PayloadV1::Inline(b"mutated".to_vec());
    assert!(matches!(
        bad_payload.verify(),
        Err(EnvelopeError::BadSignature)
    ));

    // Unsupported envelope version fails closed.
    let mut bad_ver = env;
    bad_ver.fields.env_version = ENV_VERSION + 1;
    assert!(matches!(
        bad_ver.verify(),
        Err(EnvelopeError::UnsupportedVersion(v)) if v == ENV_VERSION + 1
    ));

    // Widening scope in delegation fails closed with EnvelopeError::Chain.
    let mut widening_scope = root_chain(&root, &["read"], 10_000);
    widening_scope
        .delegate(
            &root,
            delegate.verifying_key().to_bytes(),
            vec!["admin".to_owned(), "read".to_owned()],
            9_000,
        )
        .unwrap();
    assert!(matches!(
        widening_scope.verify(),
        Err(EnvelopeError::Chain(_))
    ));

    // Widening expiry in delegation fails closed with EnvelopeError::Chain.
    let mut widening_expiry = root_chain(&root, &["read"], 10_000);
    widening_expiry
        .delegate(
            &root,
            delegate.verifying_key().to_bytes(),
            vec!["read".to_owned()],
            10_001,
        )
        .unwrap();
    assert!(matches!(
        widening_expiry.verify(),
        Err(EnvelopeError::Chain(_))
    ));
}

#[test]
fn offline_replay_admission_dedup_conflict_stale_nonce_window_and_revocation() {
    let issuer = signing_key(10);
    let chain = root_chain(&issuer, &["sync"], 10_000);
    let root_cap_id = chain.root_cap_id().unwrap();

    let env1 = make_fields(
        &issuer,
        chain.clone(),
        [0x11; 16],
        1,
        None,
        b"op-1".to_vec(),
    )
    .sign(&issuer)
    .unwrap();
    let mut admission = Admission::new();

    // Before not_before_ms -> NotYetValid; after expires_at_ms -> Expired.
    assert_eq!(
        admission.admit(&env1, 999, |_| false),
        Err(AdmissionError::NotYetValid(1_000))
    );
    assert_eq!(
        admission.admit(&env1, 10_001, |_| false),
        Err(AdmissionError::Expired(10_000))
    );

    // Revoked capability fails closed at receipt time.
    assert_eq!(
        admission.admit(&env1, 5_000, |cap| *cap == root_cap_id),
        Err(AdmissionError::Revoked(root_cap_id))
    );

    // Nonce 0 without a journal_link fails closed with UnorderedZeroNonce.
    let zero_nonce = make_fields(
        &issuer,
        chain.clone(),
        [0x12; 16],
        0,
        None,
        b"zero".to_vec(),
    )
    .sign(&issuer)
    .unwrap();
    assert_eq!(
        admission.admit(&zero_nonce, 5_000, |_| false),
        Err(AdmissionError::UnorderedZeroNonce)
    );

    // First delivery is Fresh; exact redelivery is Duplicate.
    assert_eq!(
        admission.admit(&env1, 5_000, |_| false),
        Ok(Admitted::Fresh)
    );
    assert_eq!(
        admission.admit(&env1, 5_001, |_| false),
        Ok(Admitted::Duplicate)
    );

    // Different content reusing a seen envelope_id is a Conflict.
    let conflicting = make_fields(
        &issuer,
        chain.clone(),
        [0x11; 16],
        2,
        None,
        b"op-1-tampered".to_vec(),
    )
    .sign(&issuer)
    .unwrap();
    assert_eq!(
        admission.admit(&conflicting, 5_002, |_| false),
        Err(AdmissionError::Conflict)
    );

    // New envelope_id with stale replay_nonce fails with StaleNonce.
    let stale = make_fields(&issuer, chain, [0x13; 16], 1, None, b"stale".to_vec())
        .sign(&issuer)
        .unwrap();
    assert_eq!(
        admission.admit(&stale, 5_003, |_| false),
        Err(AdmissionError::StaleNonce { nonce: 1, last: 1 })
    );
}

#[test]
fn offline_replay_admission_journal_gap_fork_and_conflict_detection() {
    let issuer = signing_key(20);
    let chain = root_chain(&issuer, &["journal"], 10_000);
    let start_id = [0x55; 32];
    let mut admission = Admission::new();

    // Genesis journal link (seq 0, all-zero prev_hash) admits Fresh.
    let j0 = make_fields(
        &issuer,
        chain.clone(),
        [0x20; 16],
        0,
        Some(JournalLinkV1 {
            start_id,
            prev_hash: [0u8; 32],
            seq: 0,
        }),
        b"entry-0".to_vec(),
    )
    .sign(&issuer)
    .unwrap();
    assert_eq!(admission.admit(&j0, 5_000, |_| false), Ok(Admitted::Fresh));
    let h0 = j0.content_hash().unwrap();

    // Skipping seq 1 to send seq 2 fails with JournalGap.
    let j2_gap = make_fields(
        &issuer,
        chain.clone(),
        [0x22; 16],
        0,
        Some(JournalLinkV1 {
            start_id,
            prev_hash: h0,
            seq: 2,
        }),
        b"entry-2".to_vec(),
    )
    .sign(&issuer)
    .unwrap();
    assert_eq!(
        admission.admit(&j2_gap, 5_001, |_| false),
        Err(AdmissionError::JournalGap {
            expected: 1,
            received: 2
        })
    );

    // Wrong prev_hash at seq 1 fails with JournalFork(1).
    let j1_fork = make_fields(
        &issuer,
        chain.clone(),
        [0x21; 16],
        0,
        Some(JournalLinkV1 {
            start_id,
            prev_hash: [0xFF; 32],
            seq: 1,
        }),
        b"entry-1-fork".to_vec(),
    )
    .sign(&issuer)
    .unwrap();
    assert_eq!(
        admission.admit(&j1_fork, 5_002, |_| false),
        Err(AdmissionError::JournalFork(1))
    );

    // Valid seq 1 admits Fresh; conflicting different envelope at seq 1 fails with JournalConflict(1).
    let j1_ok = make_fields(
        &issuer,
        chain.clone(),
        [0x23; 16],
        0,
        Some(JournalLinkV1 {
            start_id,
            prev_hash: h0,
            seq: 1,
        }),
        b"entry-1".to_vec(),
    )
    .sign(&issuer)
    .unwrap();
    assert_eq!(
        admission.admit(&j1_ok, 5_003, |_| false),
        Ok(Admitted::Fresh)
    );

    let j1_conflict = make_fields(
        &issuer,
        chain,
        [0x24; 16],
        0,
        Some(JournalLinkV1 {
            start_id,
            prev_hash: h0,
            seq: 1,
        }),
        b"entry-1-equivocation".to_vec(),
    )
    .sign(&issuer)
    .unwrap();
    assert_eq!(
        admission.admit(&j1_conflict, 5_004, |_| false),
        Err(AdmissionError::JournalConflict(1))
    );
}

#[test]
fn offline_replay_reply_route_binding_and_unknown_carrier_floor_fail_closed() {
    let issuer = signing_key(30);
    let chain = root_chain(&issuer, &["reply"], 10_000);

    let unknown_route = ReplyRouteV1 {
        adapter: "nonexistent-carrier-adapter".to_owned(),
        address: b"addr-1".to_vec(),
        min_security_tier: 1,
        correlation: None,
    };
    assert!(matches!(
        check_reply_route_floor(&unknown_route),
        Err(EnvelopeError::UnknownCarrier(_))
    ));

    let route = ReplyRouteV1 {
        adapter: "https-sse".to_owned(),
        address: b"https://relay.example/events".to_vec(),
        min_security_tier: 2,
        correlation: Some(b"corr-42".to_vec()),
    };
    let route_bytes = route.encode().unwrap();
    let route_hash = route.hash().unwrap();

    // Envelope committed to route_hash accepts matching route and rejects missing/mutated route.
    let mut committed_fields =
        make_fields(&issuer, chain.clone(), [0x30; 16], 1, None, b"req".to_vec());
    committed_fields.reply_route_hash = Some(route_hash);
    let committed_env = committed_fields.sign(&issuer).unwrap();

    // bind_reply_route now takes the carrying frame: the route travels as
    // the frame's EXT_REPLY_ROUTE extension, checked against the commitment.
    let base_frame = FrameV1 {
        major: SCHEMA_MAJOR,
        minor: 0,
        kind: 0,
        flags: 0,
        sender: issuer.verifying_key().to_bytes(),
        recipient: None,
        stream_id: 1,
        sequence: 1,
        timestamp_ms: 1000,
        extensions: Vec::new(),
        payload: Vec::new(),
    };
    let frame_bytes = committed_env
        .to_frame(base_frame.clone(), Some(&route))
        .unwrap();
    let frame = FrameV1::decode(&frame_bytes).unwrap();
    assert_eq!(
        bind_reply_route(&committed_env, &frame).unwrap(),
        Some(route)
    );

    let mut stripped = FrameV1::decode(&frame_bytes).unwrap();
    stripped.extensions.retain(|(k, _)| *k != EXT_REPLY_ROUTE);
    assert!(matches!(
        bind_reply_route(&committed_env, &stripped),
        Err(EnvelopeError::ReplyRoute(_))
    ));

    let mut mutated = FrameV1::decode(&frame_bytes).unwrap();
    for (k, v) in &mut mutated.extensions {
        if *k == EXT_REPLY_ROUTE {
            v[0] ^= 0x01;
        }
    }
    assert!(matches!(
        bind_reply_route(&committed_env, &mutated),
        Err(EnvelopeError::ReplyRoute(_))
    ));

    // Envelope with no reply_route_hash rejects an injected reply route.
    let uncommitted_env = make_fields(&issuer, chain, [0x31; 16], 2, None, b"req2".to_vec())
        .sign(&issuer)
        .unwrap();
    let plain_bytes = uncommitted_env.to_frame(base_frame, None).unwrap();
    let mut injected = FrameV1::decode(&plain_bytes).unwrap();
    injected.extensions.push((EXT_REPLY_ROUTE, route_bytes));
    assert!(matches!(
        bind_reply_route(&uncommitted_env, &injected),
        Err(EnvelopeError::ReplyRoute(_))
    ));
}
