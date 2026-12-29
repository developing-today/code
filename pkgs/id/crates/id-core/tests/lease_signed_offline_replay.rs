//! Defensive offline-replay verification tests for `id_core::lease_signed`.
//!
//! Threat model (Refs #21470):
//! - Signed leases must bind the envelope signing domain (`id/lease/v1`),
//!   envelope context (`domain_label`), grantor Ed25519 key, and canonical
//!   CBOR payload bytes.
//! - Replaying a valid signature under another lease domain, another signing
//!   domain, another grantor key, or with mutated bytes must fail closed.
//! - Non-canonical, incomplete, version-mismatched, unknown-field, or
//!   degenerate lease payloads must be refused symmetrically.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::HashProfile;
use id_core::lease::{LeaseDomain, LeaseId, WireLease};
use id_core::lease_signed::{
    LEASE_PAYLOAD_VERSION, LEASE_SIGNING_DOMAIN, LeaseSignError, SignedLease, domain_label,
};
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

const PROFILE: HashProfile = HashProfile::RawBlake3_256;

const ALL_DOMAINS: [LeaseDomain; 5] = [
    LeaseDomain::Capability,
    LeaseDomain::GrantHold,
    LeaseDomain::WorldSession,
    LeaseDomain::WriteEpoch,
    LeaseDomain::NamespaceRegistration,
];

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn sample_lease(domain: LeaseDomain) -> WireLease {
    WireLease {
        id: LeaseId(42),
        domain,
        holder: "holder-node-1".to_owned(),
        scope: [0x5A; 32],
        epoch: 7,
        granted_ttl_ms: 15_000,
        renewable: true,
        max_renew_ttl_ms: 60_000,
    }
}

fn custom_signed_lease(
    lease: &WireLease,
    signing_domain: &str,
    context: &str,
    signer_id: &str,
    key: &SigningKey,
) -> SignedLease {
    let payload = lease.canonical_bytes().unwrap();
    let body = Body {
        domain: signing_domain.to_owned(),
        context: context.to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer_id.to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(PROFILE, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    let envelope = Envelope::sign(body, payload, key).unwrap();
    let wire = envelope.canonical_bytes().unwrap();
    SignedLease::from_bytes(&wire).unwrap()
}

fn lease_map_entries(lease: &WireLease) -> Vec<(Value, Value)> {
    match lease.to_value() {
        Value::Map(entries) => entries,
        _ => unreachable!("WireLease::to_value always returns Value::Map"),
    }
}

#[test]
fn all_five_lease_domains_roundtrip_verify_and_anchor_relative_ttl() {
    let grantor = signing_key(1);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let dispatch = ProfileDispatch::default();

    for domain in ALL_DOMAINS {
        let lease = sample_lease(domain);
        let signed = SignedLease::sign(&lease, "grantor-alpha", &grantor, PROFILE).unwrap();
        let bytes = signed.to_bytes().unwrap();
        let decoded = SignedLease::from_bytes(&bytes).unwrap();

        assert_eq!(decoded.grantor_id(), "grantor-alpha");
        let verified = decoded.verify(&grantor_pk, &dispatch).unwrap();
        assert_eq!(verified, lease);

        let held = verified.anchor(5_000, 500);
        assert_eq!(held.deadline_ms, 19_500);
    }
}

#[test]
fn cross_domain_context_replay_is_refused_for_every_mismatched_pair() {
    let grantor = signing_key(2);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let dispatch = ProfileDispatch::default();

    for actual in ALL_DOMAINS {
        let lease = sample_lease(actual);
        for spoofed in ALL_DOMAINS {
            if actual == spoofed {
                continue;
            }
            let forged = custom_signed_lease(
                &lease,
                LEASE_SIGNING_DOMAIN,
                domain_label(spoofed),
                "grantor-alpha",
                &grantor,
            );
            assert_eq!(
                forged.verify(&grantor_pk, &dispatch),
                Err(LeaseSignError::ContextMismatch {
                    context: domain_label(spoofed).to_owned(),
                    domain: domain_label(actual),
                })
            );
        }
    }
}

#[test]
fn foreign_signing_domain_envelope_replay_is_refused() {
    let grantor = signing_key(3);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let dispatch = ProfileDispatch::default();
    let lease = sample_lease(LeaseDomain::Capability);

    for bad_domain in ["id/other/v1", "id/lease/v2", "id/session/v1"] {
        let forged = custom_signed_lease(
            &lease,
            bad_domain,
            domain_label(lease.domain),
            "grantor-alpha",
            &grantor,
        );
        assert_eq!(
            forged.verify(&grantor_pk, &dispatch),
            Err(LeaseSignError::WrongSigningDomain(bad_domain.to_owned()))
        );
    }
}

#[test]
fn wrong_grantor_key_is_refused_even_when_signer_id_matches() {
    let real_grantor = signing_key(4);
    let attacker = signing_key(5);
    let dispatch = ProfileDispatch::default();
    let lease = sample_lease(LeaseDomain::WriteEpoch);

    let spoofed = SignedLease::sign(&lease, "grantor-alpha", &attacker, PROFILE).unwrap();
    assert_eq!(spoofed.grantor_id(), "grantor-alpha");
    assert_eq!(
        spoofed.verify(&real_grantor.verifying_key().to_bytes(), &dispatch),
        Err(LeaseSignError::WrongGrantor)
    );
}

#[test]
fn mutated_wire_bytes_fail_decode_or_envelope_verification() {
    let grantor = signing_key(6);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let dispatch = ProfileDispatch::default();
    let lease = sample_lease(LeaseDomain::GrantHold);

    let signed = SignedLease::sign(&lease, "grantor-alpha", &grantor, PROFILE).unwrap();
    let mut wire = signed.to_bytes().unwrap();
    let last_idx = wire.len() - 1;
    wire[last_idx] ^= 0x01;

    match SignedLease::from_bytes(&wire) {
        Err(LeaseSignError::Envelope(_)) => {}
        Ok(decoded) => {
            assert!(matches!(
                decoded.verify(&grantor_pk, &dispatch),
                Err(LeaseSignError::Envelope(_))
            ));
        }
        Err(other) => unreachable!("unexpected non-envelope error: {other:?}"),
    }
}

#[test]
fn strict_cbor_schema_refuses_unknown_missing_bad_version_and_bad_scope() {
    let lease = sample_lease(LeaseDomain::WorldSession);

    // Unknown field
    let mut with_extra = lease_map_entries(&lease);
    with_extra.push((Value::Text("extra".to_owned()), Value::UInt(1)));
    let bytes = encode_canonical(&Value::Map(with_extra)).unwrap();
    assert_eq!(
        WireLease::from_canonical_bytes(&bytes),
        Err(LeaseSignError::Payload {
            field: "lease",
            problem: "has an unknown field",
        })
    );

    // Unsupported versions (0 and LEASE_PAYLOAD_VERSION + 1)
    for bad_ver in [0u64, LEASE_PAYLOAD_VERSION + 1] {
        let mut entries = lease_map_entries(&lease);
        for (k, v) in &mut entries {
            if *k == Value::Text("v".to_owned()) {
                *v = Value::UInt(bad_ver);
            }
        }
        let bytes = encode_canonical(&Value::Map(entries)).unwrap();
        assert_eq!(
            WireLease::from_canonical_bytes(&bytes),
            Err(LeaseSignError::Payload {
                field: "v",
                problem: "is not a supported version",
            })
        );
    }

    // Missing required field (`granted_ttl_ms`)
    let mut missing = lease_map_entries(&lease);
    missing.retain(|(k, _)| *k != Value::Text("granted_ttl_ms".to_owned()));
    let bytes = encode_canonical(&Value::Map(missing)).unwrap();
    assert_eq!(
        WireLease::from_canonical_bytes(&bytes),
        Err(LeaseSignError::Payload {
            field: "granted_ttl_ms",
            problem: "is missing",
        })
    );

    // Wrong scope length (31 bytes and 33 bytes)
    for bad_len in [31usize, 33usize] {
        let mut entries = lease_map_entries(&lease);
        for (k, v) in &mut entries {
            if *k == Value::Text("scope".to_owned()) {
                *v = Value::Bytes(vec![0xAB; bad_len]);
            }
        }
        let bytes = encode_canonical(&Value::Map(entries)).unwrap();
        assert_eq!(
            WireLease::from_canonical_bytes(&bytes),
            Err(LeaseSignError::Payload {
                field: "scope",
                problem: "is not 32 bytes",
            })
        );
    }

    // Unknown domain label
    let mut bad_domain = lease_map_entries(&lease);
    for (k, v) in &mut bad_domain {
        if *k == Value::Text("domain".to_owned()) {
            *v = Value::Text("root_override".to_owned());
        }
    }
    let bytes = encode_canonical(&Value::Map(bad_domain)).unwrap();
    assert_eq!(
        WireLease::from_canonical_bytes(&bytes),
        Err(LeaseSignError::Payload {
            field: "domain",
            problem: "is unknown",
        })
    );

    // Non-map top-level value
    let non_map = encode_canonical(&Value::UInt(1)).unwrap();
    assert_eq!(
        WireLease::from_canonical_bytes(&non_map),
        Err(LeaseSignError::Payload {
            field: "lease",
            problem: "is not a map",
        })
    );
}

#[test]
fn degenerate_holder_epoch_and_ttl_are_rejected_at_sign_and_decode() {
    let grantor = signing_key(7);

    let mut empty_holder = sample_lease(LeaseDomain::NamespaceRegistration);
    empty_holder.holder = "\t  \n".to_owned();
    assert_eq!(
        SignedLease::sign(&empty_holder, "grantor-alpha", &grantor, PROFILE),
        Err(LeaseSignError::Payload {
            field: "holder",
            problem: "is empty",
        })
    );
    assert_eq!(
        WireLease::from_canonical_bytes(&empty_holder.canonical_bytes().unwrap()),
        Err(LeaseSignError::Payload {
            field: "holder",
            problem: "is empty",
        })
    );

    let mut zero_epoch = sample_lease(LeaseDomain::NamespaceRegistration);
    zero_epoch.epoch = 0;
    assert_eq!(
        SignedLease::sign(&zero_epoch, "grantor-alpha", &grantor, PROFILE),
        Err(LeaseSignError::Payload {
            field: "epoch",
            problem: "must be greater than zero",
        })
    );

    let mut zero_ttl = sample_lease(LeaseDomain::NamespaceRegistration);
    zero_ttl.granted_ttl_ms = 0;
    assert_eq!(
        SignedLease::sign(&zero_ttl, "grantor-alpha", &grantor, PROFILE),
        Err(LeaseSignError::Payload {
            field: "granted_ttl_ms",
            problem: "must be greater than zero",
        })
    );
}
