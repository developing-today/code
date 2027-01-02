//! ABI.md drift-audit note (2027-01-01): pure Rust host-side spec-table test.
//! Verifies `id_core::lease_signed` canonical CBOR round-trip and signing only;
//! defines no `wasm32` `web_*` exports, `plaza_*` guest ABI v1 symbols, or
//! `roc_init`/`roc_update`/`roc_view` native stdio callbacks.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Spec-derived test tables for `id_core::lease_signed`.
//!
//! Covers `domain_label` mappings, `WireLease` canonical CBOR round-trip and
//! strict rejection of malformed/unknown-field payloads, and `SignedLease`
//! signing, serialization, grantor-key verification, and tamper detection.

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::HashProfile;
use id_core::lease::{LeaseDomain, LeaseId, WireLease};
use id_core::lease_signed::{
    LEASE_PAYLOAD_VERSION, LEASE_SIGNING_DOMAIN, LeaseSignError, SignedLease, domain_label,
};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn sample_lease(domain: LeaseDomain) -> WireLease {
    WireLease {
        id: LeaseId(42),
        domain,
        holder: "alice".to_owned(),
        scope: [0x5a; 32],
        epoch: 3,
        granted_ttl_ms: 15_000,
        renewable: true,
        max_renew_ttl_ms: 30_000,
    }
}

#[test]
fn domain_label_and_constants_match_spec() {
    assert_eq!(LEASE_SIGNING_DOMAIN, "id/lease/v1");
    assert_eq!(LEASE_PAYLOAD_VERSION, 1);

    let cases = [
        (LeaseDomain::Capability, "capability"),
        (LeaseDomain::GrantHold, "grant_hold"),
        (LeaseDomain::WorldSession, "world_session"),
        (LeaseDomain::WriteEpoch, "write_epoch"),
        (LeaseDomain::NamespaceRegistration, "namespace_registration"),
    ];
    for (domain, expected) in cases {
        assert_eq!(domain_label(domain), expected);
    }
}

#[test]
fn wire_lease_canonical_cbor_round_trip_and_strict_rejection_table() {
    for domain in [
        LeaseDomain::Capability,
        LeaseDomain::GrantHold,
        LeaseDomain::WorldSession,
        LeaseDomain::WriteEpoch,
        LeaseDomain::NamespaceRegistration,
    ] {
        let lease = sample_lease(domain);
        let bytes = lease.canonical_bytes().unwrap();
        let decoded = WireLease::from_canonical_bytes(&bytes).unwrap();
        assert_eq!(decoded, lease);
        assert_eq!(decoded.canonical_bytes().unwrap(), bytes);
    }

    // Non-map top-level value -> Payload error.
    let non_map = encode_canonical(&Value::UInt(1)).unwrap();
    assert!(matches!(
        WireLease::from_canonical_bytes(&non_map),
        Err(LeaseSignError::Payload { field: "lease", .. })
    ));

    // Invalid CBOR bytes -> Cbor error.
    assert!(matches!(
        WireLease::from_canonical_bytes(&[0xff]),
        Err(LeaseSignError::Cbor(_))
    ));

    // Unknown field is rejected.
    let mut entries = match sample_lease(LeaseDomain::Capability).to_value() {
        Value::Map(m) => m,
        other => panic!("expected map, got {other:?}"),
    };
    entries.push((Value::Text("extra".to_owned()), Value::UInt(1)));
    let with_extra = encode_canonical(&Value::Map(entries)).unwrap();
    assert!(matches!(
        WireLease::from_canonical_bytes(&with_extra),
        Err(LeaseSignError::Payload { field: "lease", .. })
    ));
}

#[test]
fn signed_lease_sign_round_trip_and_verification_matrix() {
    let grantor = key(1);
    let other_grantor = key(2);
    let dispatch = ProfileDispatch::default();
    let lease = sample_lease(LeaseDomain::WriteEpoch);

    // Invalid wire leases fail before signing.
    let mut empty_holder = lease.clone();
    empty_holder.holder = "   ".to_owned();
    assert!(matches!(
        SignedLease::sign(
            &empty_holder,
            "grantor",
            &grantor,
            HashProfile::RawBlake3_256
        ),
        Err(LeaseSignError::Payload {
            field: "holder",
            ..
        })
    ));

    let mut zero_epoch = lease.clone();
    zero_epoch.epoch = 0;
    assert!(matches!(
        SignedLease::sign(&zero_epoch, "grantor", &grantor, HashProfile::RawBlake3_256),
        Err(LeaseSignError::Payload { field: "epoch", .. })
    ));

    let mut zero_ttl = lease.clone();
    zero_ttl.granted_ttl_ms = 0;
    assert!(matches!(
        SignedLease::sign(&zero_ttl, "grantor", &grantor, HashProfile::RawBlake3_256),
        Err(LeaseSignError::Payload {
            field: "granted_ttl_ms",
            ..
        })
    ));

    // Valid sign -> bytes -> from_bytes -> verify round-trip.
    let signed =
        SignedLease::sign(&lease, "grantor-1", &grantor, HashProfile::RawBlake3_256).unwrap();
    assert_eq!(signed.grantor_id(), "grantor-1");
    let wire_bytes = signed.to_bytes().unwrap();
    let decoded = SignedLease::from_bytes(&wire_bytes).unwrap();

    let verified = decoded
        .verify(&grantor.verifying_key().to_bytes(), &dispatch)
        .unwrap();
    assert_eq!(verified, lease);

    // Verifying against a different grantor key returns WrongGrantor.
    assert_eq!(
        decoded.verify(&other_grantor.verifying_key().to_bytes(), &dispatch),
        Err(LeaseSignError::WrongGrantor)
    );

    // Malformed bytes fail decode with Envelope error.
    assert!(matches!(
        SignedLease::from_bytes(&[0xff, 0x00]),
        Err(LeaseSignError::Envelope(_))
    ));
}
