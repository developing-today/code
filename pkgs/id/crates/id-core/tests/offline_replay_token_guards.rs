//! Defensive offline-replay verification guards for `id_core::jini_lease::token`.
//!
//! Covers clock-skew-immune `LeaseToken` and `LeaseCancelled` sign-time validation
//! (`#6487`), canonical CBOR round-trip verification, issuer-key pinning,
//! tamper detection, and cross-lease cancellation mismatch rejection.
//!
//! Refs #6487

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::jini_lease::{
    LEASE_WIRE_VERSION, LeaseCancelled, LeaseCancelledRecord, LeaseDomain, LeaseError, LeaseGrant,
    LeaseId, LeaseToken, MAX_LEASE_TTL_MS,
};

fn signing_key(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes[0] = seed.wrapping_mul(41).wrapping_add(13);
    bytes[1] = seed;
    bytes[31] = seed ^ 0x5A;
    SigningKey::from_bytes(&bytes)
}

fn valid_grant(issuer: &SigningKey, holder: &SigningKey, id_byte: u8) -> LeaseGrant {
    LeaseGrant {
        version: LEASE_WIRE_VERSION,
        lease_id: LeaseId([id_byte; 16]),
        domain: LeaseDomain::WriteEpoch,
        resource_id: "journal/world-alpha".to_owned(),
        scope_id: "scope-alpha".to_owned(),
        scope_digest: [0x22; 32],
        issuer_pk: issuer.verifying_key().to_bytes(),
        holder_pk: holder.verifying_key().to_bytes(),
        epoch: 1,
        granted_ttl_ms: 30_000,
        renewable: true,
        max_renew_ttl_ms: 60_000,
        renewer_delegate_pk: None,
    }
}

#[test]
fn lease_token_round_trip_and_tamper_or_wrong_issuer_fail_closed() {
    let issuer = signing_key(1);
    let holder = signing_key(2);
    let other_issuer = signing_key(3);

    let grant = valid_grant(&issuer, &holder, 0x07);
    // Sign-time issuer mismatch must fail before producing a token.
    assert!(LeaseToken::sign(grant.clone(), &other_issuer).is_err());

    let token = LeaseToken::sign(grant, &issuer).unwrap();
    assert_eq!(token.verify(), Ok(()));
    assert_eq!(
        token.verify_from_issuer(&issuer.verifying_key().to_bytes()),
        Ok(())
    );
    assert!(
        token
            .verify_from_issuer(&other_issuer.verifying_key().to_bytes())
            .is_err()
    );

    let encoded = token.to_canonical_cbor().unwrap();
    let decoded = LeaseToken::decode_and_verify(&encoded).unwrap();
    assert_eq!(decoded, token);
    assert_eq!(
        decoded.token_digest().unwrap(),
        token.token_digest().unwrap()
    );

    // Tampering with a signed grant field must break signature verification.
    let mut tampered = token;
    tampered.grant.epoch = 2;
    assert!(tampered.verify().is_err());
}

#[test]
fn zero_ttl_zero_lease_id_and_oversize_ttl_are_rejected_at_sign_time() {
    let issuer = signing_key(10);
    let holder = signing_key(11);

    let mut zero_id = valid_grant(&issuer, &holder, 0x00);
    zero_id.lease_id = LeaseId([0u8; 16]);
    assert!(matches!(
        LeaseToken::sign(zero_id, &issuer),
        Err(LeaseError::ZeroLeaseId)
    ));

    let mut zero_ttl = valid_grant(&issuer, &holder, 0x01);
    zero_ttl.granted_ttl_ms = 0;
    assert!(matches!(
        LeaseToken::sign(zero_ttl, &issuer),
        Err(LeaseError::ZeroTtl)
    ));

    let mut huge_ttl = valid_grant(&issuer, &holder, 0x02);
    huge_ttl.granted_ttl_ms = MAX_LEASE_TTL_MS + 1;
    assert!(matches!(
        LeaseToken::sign(huge_ttl, &issuer),
        Err(LeaseError::TtlExceedsProtocolLimit { .. })
    ));
}

#[test]
fn lease_cancelled_rejects_cross_lease_replay() {
    let issuer = signing_key(20);
    let holder = signing_key(21);

    let token_a = LeaseToken::sign(valid_grant(&issuer, &holder, 0x0A), &issuer).unwrap();
    let token_b = LeaseToken::sign(valid_grant(&issuer, &holder, 0x0B), &issuer).unwrap();

    let cancel_a = LeaseCancelled::sign(
        LeaseCancelledRecord {
            version: LEASE_WIRE_VERSION,
            lease_id: token_a.grant.lease_id,
            domain: token_a.grant.domain,
            resource_id: token_a.grant.resource_id.clone(),
            issuer_pk: token_a.grant.issuer_pk,
            holder_pk: token_a.grant.holder_pk,
            cancelled_by_pk: issuer.verifying_key().to_bytes(),
            final_epoch: token_a.grant.epoch,
            reason: Some("revoked after offline divergence".to_owned()),
        },
        &issuer,
    )
    .unwrap();

    assert_eq!(cancel_a.verify_for_lease(&token_a), Ok(()));
    assert!(matches!(
        cancel_a.verify_for_lease(&token_b),
        Err(LeaseError::CancelMismatch { .. })
    ));
}
