//! Defensive offline-replay adversarial verification tests for
//! `id_core::jini_lease::token` (Refs #6487).
//!
//! Exercises `LeaseToken` sign-time validation, issuer verification, canonical
//! CBOR round-trip and trailing-byte rejection, clock-skew-immune local window
//! anchoring, `LeaseCancelled` authorization and cross-lease replay rejection,
//! and `LeaseRenewalDelegate` monotonic attenuation, depth capping, pinned-key
//! enforcement, and non-exercisable capability invariants.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::jini_lease::{
    LEASE_WIRE_VERSION, LeaseCancelled, LeaseCancelledRecord, LeaseDomain, LeaseError, LeaseGrant,
    LeaseId, LeaseRenewalDelegate, LeaseToken, scope_digest_for,
};

fn signing_key(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes[0] = seed.wrapping_mul(31).wrapping_add(7);
    bytes[1] = seed;
    bytes[31] = seed ^ 0x5A;
    SigningKey::from_bytes(&bytes)
}

fn sample_grant(
    issuer: &SigningKey,
    holder: &SigningKey,
    nonce: u64,
    renewable: bool,
    renewer_delegate_pk: Option<[u8; 32]>,
) -> LeaseGrant {
    let issuer_pk = issuer.verifying_key().to_bytes();
    let holder_pk = holder.verifying_key().to_bytes();
    let domain = LeaseDomain::WriteEpoch;
    let resource_id = "world/alpha/write-head";
    let scope_id = "scope/primary";
    LeaseGrant {
        version: LEASE_WIRE_VERSION,
        lease_id: LeaseId::derive_deterministic(&issuer_pk, domain, resource_id, nonce),
        domain,
        resource_id: resource_id.to_owned(),
        scope_id: scope_id.to_owned(),
        scope_digest: scope_digest_for(domain, resource_id, scope_id, b"write-epoch-v1"),
        issuer_pk,
        holder_pk,
        epoch: 1,
        granted_ttl_ms: 30_000,
        renewable,
        max_renew_ttl_ms: if renewable { 60_000 } else { 0 },
        renewer_delegate_pk,
    }
}

#[test]
fn offline_replay_lease_token_roundtrip_issuer_check_and_tamper_rejection() {
    let issuer = signing_key(1);
    let holder = signing_key(2);
    let other_issuer = signing_key(3);

    let grant = sample_grant(&issuer, &holder, 1, true, None);
    let token = LeaseToken::sign(grant.clone(), &issuer).unwrap();
    assert!(token.verify().is_ok());
    assert!(
        token
            .verify_from_issuer(&issuer.verifying_key().to_bytes())
            .is_ok()
    );
    assert!(matches!(
        token.verify_from_issuer(&other_issuer.verifying_key().to_bytes()),
        Err(LeaseError::IssuerMismatch)
    ));

    // Sign-time mismatch fails closed (#6487).
    assert!(matches!(
        LeaseToken::sign(grant.clone(), &other_issuer),
        Err(LeaseError::SigningKeyMismatch)
    ));

    // All-zero LeaseId fails closed.
    let mut zero_id_grant = grant;
    zero_id_grant.lease_id = LeaseId::new([0u8; 16]);
    assert!(matches!(
        LeaseToken::sign(zero_id_grant, &issuer),
        Err(LeaseError::ZeroLeaseId)
    ));

    // Canonical CBOR round-trip and trailing-byte rejection.
    let cbor = token.to_canonical_cbor().unwrap();
    let decoded = LeaseToken::decode_and_verify(&cbor).unwrap();
    assert_eq!(decoded, token);
    assert_eq!(
        decoded.token_digest().unwrap(),
        token.token_digest().unwrap()
    );

    let mut trailing = cbor;
    trailing.push(0x00);
    assert!(LeaseToken::decode_canonical(&trailing).is_err());

    // Single-bit signature tamper and post-signature epoch tamper fail closed.
    let mut bad_sig = token.clone();
    bad_sig.signature[0] ^= 0x01;
    assert!(bad_sig.verify().is_err());

    let mut bad_epoch = token.clone();
    bad_epoch.grant.epoch = 2;
    assert!(bad_epoch.verify().is_err());

    // Local monotonic anchoring is clock-skew-immune and half-open.
    let window = token.anchor_local(10_000).unwrap();
    assert_eq!(window.granted_at_mono_ms, 10_000);
    assert_eq!(window.deadline_mono_ms, 40_000);
}

#[test]
fn offline_replay_lease_cancelled_enforces_signer_authorization_and_lease_binding() {
    let issuer = signing_key(10);
    let holder = signing_key(11);
    let outsider = signing_key(12);

    let token = LeaseToken::sign(sample_grant(&issuer, &holder, 10, true, None), &issuer).unwrap();
    let other_token =
        LeaseToken::sign(sample_grant(&issuer, &holder, 11, true, None), &issuer).unwrap();

    // Holder-signed cancellation verifies and binds to its lease.
    let holder_record = LeaseCancelledRecord {
        version: LEASE_WIRE_VERSION,
        lease_id: token.lease_id(),
        domain: token.domain(),
        resource_id: token.grant.resource_id.clone(),
        issuer_pk: *token.issuer_pk(),
        holder_pk: *token.holder_pk(),
        cancelled_by_pk: *token.holder_pk(),
        final_epoch: token.epoch(),
        reason: Some("holder graceful release".to_owned()),
    };
    let cancelled = LeaseCancelled::sign(holder_record, &holder).unwrap();
    let cbor = cancelled.to_canonical_cbor().unwrap();
    let decoded = LeaseCancelled::decode_and_verify(&cbor).unwrap();
    assert_eq!(decoded, cancelled);
    assert!(decoded.verify_for_lease(&token).is_ok());

    // Replaying cancellation against a different lease fails closed.
    assert!(decoded.verify_for_lease(&other_token).is_err());

    // Tampered cancellation signature fails closed.
    let mut bad_sig = cancelled;
    bad_sig.signature[63] ^= 0x01;
    assert!(bad_sig.verify().is_err());

    // Outsider cannot sign a cancellation for another lease.
    let outsider_record = LeaseCancelledRecord {
        version: LEASE_WIRE_VERSION,
        lease_id: token.lease_id(),
        domain: token.domain(),
        resource_id: token.grant.resource_id.clone(),
        issuer_pk: *token.issuer_pk(),
        holder_pk: *token.holder_pk(),
        cancelled_by_pk: outsider.verifying_key().to_bytes(),
        final_epoch: token.epoch(),
        reason: Some("unauthorized cancel".to_owned()),
    };
    assert!(LeaseCancelled::sign(outsider_record, &outsider).is_err());
}

#[test]
fn offline_replay_renewal_delegate_chain_enforces_attenuation_depth_and_pinning() {
    let issuer = signing_key(20);
    let holder = signing_key(21);
    let del1 = signing_key(22);
    let del2 = signing_key(23);
    let outsider = signing_key(24);

    // Non-renewable lease rejects root delegation.
    let non_renewable =
        LeaseToken::sign(sample_grant(&issuer, &holder, 20, false, None), &issuer).unwrap();
    assert!(matches!(
        LeaseRenewalDelegate::sign_root(
            &non_renewable,
            del1.verifying_key().to_bytes(),
            10_000,
            20_000,
            &holder,
        ),
        Err(LeaseError::LeaseNotRenewable { .. })
    ));

    // Pinned renewer_delegate_pk rejects a mismatched root delegate.
    let pinned_token = LeaseToken::sign(
        sample_grant(
            &issuer,
            &holder,
            21,
            true,
            Some(del1.verifying_key().to_bytes()),
        ),
        &issuer,
    )
    .unwrap();
    assert!(matches!(
        LeaseRenewalDelegate::sign_root(
            &pinned_token,
            outsider.verifying_key().to_bytes(),
            30_000,
            40_000,
            &holder,
        ),
        Err(LeaseError::DelegateMismatch { .. })
    ));

    // Unrelated third party cannot sign a root delegate.
    assert!(matches!(
        LeaseRenewalDelegate::sign_root(
            &pinned_token,
            del1.verifying_key().to_bytes(),
            30_000,
            40_000,
            &outsider,
        ),
        Err(LeaseError::SigningKeyMismatch)
    ));

    // Valid root delegate + attenuated child delegate chain.
    let root = LeaseRenewalDelegate::sign_root(
        &pinned_token,
        del1.verifying_key().to_bytes(),
        30_000,
        40_000,
        &holder,
    )
    .unwrap();
    assert!(!root.capabilities_exercisable());
    let root_cbor = root.to_canonical_cbor().unwrap();
    assert_eq!(
        LeaseRenewalDelegate::decode_and_verify(&root_cbor).unwrap(),
        root
    );

    // Widening max_renew_ttl_ms or delegate_ttl_ms during attenuation fails closed.
    assert!(matches!(
        root.attenuate(del2.verifying_key().to_bytes(), 30_001, 20_000, 4, &del1),
        Err(LeaseError::DelegateWidening { .. })
    ));
    assert!(matches!(
        root.attenuate(del2.verifying_key().to_bytes(), 20_000, 40_001, 4, &del1),
        Err(LeaseError::DelegateWidening { .. })
    ));

    // Narrowed child delegate verifies cleanly as a 2-link chain.
    let child = root
        .attenuate(del2.verifying_key().to_bytes(), 20_000, 30_000, 4, &del1)
        .unwrap();
    assert!(!child.capabilities_exercisable());
    let chain = [root.clone(), child.clone()];
    let leaf = LeaseRenewalDelegate::verify_chain(&chain, &pinned_token, 4).unwrap();
    assert_eq!(leaf, &child);

    // Empty chain, depth cap exceeded, reversed order, and tampered signature fail closed.
    assert!(matches!(
        LeaseRenewalDelegate::verify_chain(&[], &pinned_token, 4),
        Err(LeaseError::EmptyDelegationChain)
    ));
    assert!(matches!(
        LeaseRenewalDelegate::verify_chain(&[root.clone(), child.clone()], &pinned_token, 1),
        Err(LeaseError::DelegationDepthExceeded { .. })
    ));
    assert!(
        LeaseRenewalDelegate::verify_chain(&[child.clone(), root.clone()], &pinned_token, 4)
            .is_err()
    );
    let mut bad_child = child;
    bad_child.signature[0] ^= 0x01;
    assert!(LeaseRenewalDelegate::verify_chain(&[root, bad_child], &pinned_token, 4).is_err());
}
