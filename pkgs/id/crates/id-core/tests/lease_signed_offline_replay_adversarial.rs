//! Defensive offline-replay integration tests for `id_core::lease_signed`.
//!
//! Covers all five `LeaseDomain` context-isolation guarantees, wrong signing
//! domain / wrong grantor / bit-flip / trailing-byte rejection, pre-sign
//! validation of holder/epoch/TTL, strict canonical-CBOR payload decoding
//! (version, unknown/missing fields, scope length, unknown domain), and
//! clock-skew-safe anchoring after verification.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::HashProfile;
use id_core::lease::{LeaseDomain, LeaseId, WireLease};
use id_core::lease_signed::{
    LEASE_SIGNING_DOMAIN, LeaseSignError, SignedLease, domain_label,
};
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

const PROFILE: HashProfile = HashProfile::RawBlake3_256;

fn grantor_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn sample_lease(domain: LeaseDomain) -> WireLease {
    WireLease {
        id: LeaseId(42),
        domain,
        holder: "holder-node-1".to_owned(),
        scope: [0x5Au8; 32],
        epoch: 3,
        granted_ttl_ms: 10_000,
        renewable: true,
        max_renew_ttl_ms: 30_000,
    }
}

fn signed_custom_envelope(
    lease: &WireLease,
    signing_domain: &str,
    context: &str,
    key: &SigningKey,
) -> SignedLease {
    let payload = lease.canonical_bytes().expect("lease should encode");
    let body = Body {
        domain: signing_domain.to_owned(),
        context: context.to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "grantor-1".to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(PROFILE, &payload).expect("payload id should hash"),
        payload_length: payload.len() as u64,
    };
    let envelope = Envelope::sign(body, payload, key).expect("envelope should sign");
    let raw = envelope
        .canonical_bytes()
        .expect("envelope should encode canonically");
    SignedLease::from_bytes(&raw).expect("envelope bytes should decode as SignedLease")
}

#[test]
fn offline_replay_all_five_lease_domains_round_trip_and_isolate_context() {
    let key = grantor_key(0x11);
    let vk = key.verifying_key().to_bytes();
    let dispatch = ProfileDispatch::default();

    let domains = [
        (LeaseDomain::Capability, "capability"),
        (LeaseDomain::GrantHold, "grant_hold"),
        (LeaseDomain::WorldSession, "world_session"),
        (LeaseDomain::WriteEpoch, "write_epoch"),
        (LeaseDomain::NamespaceRegistration, "namespace_registration"),
    ];

    let mut seen_wire = Vec::new();
    for (domain, expected_label) in domains {
        assert_eq!(domain_label(domain), expected_label);
        let lease = sample_lease(domain);
        let signed =
            SignedLease::sign(&lease, "grantor-1", &key, PROFILE).expect("lease should sign");
        let wire = signed.to_bytes().expect("signed lease should encode");
        assert!(!seen_wire.contains(&wire));
        seen_wire.push(wire.clone());

        let parsed = SignedLease::from_bytes(&wire).expect("wire bytes should decode");
        assert_eq!(parsed.grantor_id(), "grantor-1");
        let verified = parsed
            .verify(&vk, &dispatch)
            .expect("valid lease should verify");
        assert_eq!(verified, lease);
    }

    // Envelope context naming "capability" over a WriteEpoch payload must fail closed.
    let mismatched = signed_custom_envelope(
        &sample_lease(LeaseDomain::WriteEpoch),
        LEASE_SIGNING_DOMAIN,
        "capability",
        &key,
    );
    assert_eq!(
        mismatched.verify(&vk, &dispatch),
        Err(LeaseSignError::ContextMismatch {
            context: "capability".to_owned(),
            domain: "write_epoch",
        })
    );
}

#[test]
fn offline_replay_wrong_signing_domain_wrong_grantor_and_bit_flip_fail_closed() {
    let grantor_a = grantor_key(0x21);
    let grantor_b = grantor_key(0x22);
    let dispatch = ProfileDispatch::default();
    let lease = sample_lease(LeaseDomain::WriteEpoch);

    // Wrong signing domain must fail with WrongSigningDomain before payload trust.
    let foreign_domain = signed_custom_envelope(&lease, "id/other/v1", "write_epoch", &grantor_a);
    assert_eq!(
        foreign_domain.verify(&grantor_a.verifying_key().to_bytes(), &dispatch),
        Err(LeaseSignError::WrongSigningDomain("id/other/v1".to_owned()))
    );

    // Valid lease checked against a different grantor key fails with WrongGrantor.
    let signed = SignedLease::sign(&lease, "grantor-a", &grantor_a, PROFILE)
        .expect("valid lease should sign");
    assert_eq!(
        signed.verify(&grantor_b.verifying_key().to_bytes(), &dispatch),
        Err(LeaseSignError::WrongGrantor)
    );

    // Trailing byte must fail envelope decode.
    let wire = signed.to_bytes().expect("signed lease should encode");
    let mut with_trailing = wire.clone();
    with_trailing.push(0x00);
    assert!(matches!(
        SignedLease::from_bytes(&with_trailing),
        Err(LeaseSignError::Envelope(_))
    ));

    // Flipping a bit in the trailing signature byte must fail decode or verify.
    let mut tampered = wire;
    let last = tampered.len() - 1;
    tampered[last] ^= 0x01;
    match SignedLease::from_bytes(&tampered) {
        Err(LeaseSignError::Envelope(_)) => {}
        Ok(parsed) => {
            assert!(matches!(
                parsed.verify(&grantor_a.verifying_key().to_bytes(), &dispatch),
                Err(LeaseSignError::Envelope(_))
            ));
        }
        Err(other) => panic!("unexpected error variant for tampered signature: {other:?}"),
    }
}

#[test]
fn offline_replay_sign_rejects_empty_holder_zero_epoch_and_zero_ttl() {
    let key = grantor_key(0x31);

    for bad_holder in ["", "   "] {
        let mut lease = sample_lease(LeaseDomain::Capability);
        lease.holder = bad_holder.to_owned();
        assert!(matches!(
            SignedLease::sign(&lease, "grantor-1", &key, PROFILE),
            Err(LeaseSignError::Payload {
                field: "holder",
                ..
            })
        ));
    }

    let mut zero_epoch = sample_lease(LeaseDomain::Capability);
    zero_epoch.epoch = 0;
    assert!(matches!(
        SignedLease::sign(&zero_epoch, "grantor-1", &key, PROFILE),
        Err(LeaseSignError::Payload { field: "epoch", .. })
    ));

    let mut zero_ttl = sample_lease(LeaseDomain::Capability);
    zero_ttl.granted_ttl_ms = 0;
    assert!(matches!(
        SignedLease::sign(&zero_ttl, "grantor-1", &key, PROFILE),
        Err(LeaseSignError::Payload {
            field: "granted_ttl_ms",
            ..
        })
    ));
}

#[test]
fn offline_replay_wire_lease_decode_rejects_unknown_version_unknown_field_bad_scope_and_trailing_bytes() {
    let base = sample_lease(LeaseDomain::GrantHold);
    let Value::Map(base_entries) = base.to_value() else {
        panic!("WireLease::to_value must return a CBOR map");
    };

    // Unsupported version v=2.
    let mut bad_v = base_entries.clone();
    for (k, v) in &mut bad_v {
        if *k == Value::Text("v".to_owned()) {
            *v = Value::UInt(2);
        }
    }
    let bad_v_bytes = encode_canonical(&Value::Map(bad_v)).expect("map encodes");
    assert!(matches!(
        WireLease::from_canonical_bytes(&bad_v_bytes),
        Err(LeaseSignError::Payload { field: "v", .. })
    ));

    // Unknown field in map.
    let mut extra_field = base_entries.clone();
    extra_field.push((Value::Text("extra".to_owned()), Value::UInt(1)));
    let extra_bytes = encode_canonical(&Value::Map(extra_field)).expect("map encodes");
    assert!(matches!(
        WireLease::from_canonical_bytes(&extra_bytes),
        Err(LeaseSignError::Payload { field: "lease", .. })
    ));

    // Missing required field ("epoch").
    let missing_epoch: Vec<_> = base_entries
        .iter()
        .filter(|(k, _)| *k != Value::Text("epoch".to_owned()))
        .cloned()
        .collect();
    let missing_bytes = encode_canonical(&Value::Map(missing_epoch)).expect("map encodes");
    assert!(matches!(
        WireLease::from_canonical_bytes(&missing_bytes),
        Err(LeaseSignError::Payload { field: "epoch", .. })
    ));

    // Wrong scope lengths (31 and 33 bytes).
    for bad_len in [31usize, 33usize] {
        let mut bad_scope = base_entries.clone();
        for (k, v) in &mut bad_scope {
            if *k == Value::Text("scope".to_owned()) {
                *v = Value::Bytes(vec![0x77; bad_len]);
            }
        }
        let scope_bytes = encode_canonical(&Value::Map(bad_scope)).expect("map encodes");
        assert!(matches!(
            WireLease::from_canonical_bytes(&scope_bytes),
            Err(LeaseSignError::Payload { field: "scope", .. })
        ));
    }

    // Unknown domain label.
    let mut bad_domain = base_entries;
    for (k, v) in &mut bad_domain {
        if *k == Value::Text("domain".to_owned()) {
            *v = Value::Text("unknown_domain".to_owned());
        }
    }
    let domain_bytes = encode_canonical(&Value::Map(bad_domain)).expect("map encodes");
    assert!(matches!(
        WireLease::from_canonical_bytes(&domain_bytes),
        Err(LeaseSignError::Payload {
            field: "domain",
            ..
        })
    ));

    // Trailing byte after valid canonical WireLease bytes.
    let mut trailing = base.canonical_bytes().expect("base lease encodes");
    trailing.push(0x00);
    assert!(matches!(
        WireLease::from_canonical_bytes(&trailing),
        Err(LeaseSignError::Cbor(_))
    ));
}

#[test]
fn offline_replay_verified_lease_anchoring_applies_clock_skew_margin_deterministically() {
    let key = grantor_key(0x41);
    let lease = sample_lease(LeaseDomain::WorldSession);
    let signed = SignedLease::sign(&lease, "grantor-clock", &key, PROFILE)
        .expect("world session lease should sign");
    let verified = signed
        .verify(
            &key.verifying_key().to_bytes(),
            &ProfileDispatch::default(),
        )
        .expect("signed lease should verify");

    // Normal margin: deadline = received_at_ms + (granted_ttl_ms - margin_ms).
    let held = verified.clone().anchor(5_000, 500);
    assert_eq!(held.deadline_ms, 14_500);
    assert!(held.is_live(14_499));
    assert!(!held.is_live(14_500));

    // Margin exceeding granted_ttl_ms saturates cleanly to immediate expiry (no underflow).
    let immediate_expire = verified.anchor(5_000, 12_000);
    assert_eq!(immediate_expire.deadline_ms, 5_000);
    assert!(!immediate_expire.is_live(5_000));
}
