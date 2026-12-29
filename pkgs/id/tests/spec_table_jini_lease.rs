#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Spec-derived test table: `jini_lease` constants, domains, IDs, local windows,
//! epoch fences, negotiation clamping, and signed tokens/cancellations (issue #20793).
//!
//! Contract in `pkgs/id/crates/id-core/src/jini_lease/`:
//! - Wire version is `1`, bounded limits (`256` bytes/batch, `365d` max TTL, depth `8`,
//!   `16` delegates/lease), and all 6 public domain tags are NUL-terminated and distinct.
//! - `LeaseDomain::ALL` covers discriminants `1..=5` and canonical snake_case strings.
//! - `LeaseId` forbids all-zero IDs; `derive_deterministic` is non-zero and deterministic.
//! - `LocalLeaseWindow` models half-open `[granted_at, deadline)` monotonic windows.
//! - `LeaseFence` enforces strictly monotonic epochs and rejects stale epochs or overflow.
//! - `negotiate_lease` clamps TTL to policy bounds atomically without mutating `fence` on error;
//!   `LeaseToken` and `LeaseCancelled` round-trip canonical CBOR with strict Ed25519 verification.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::jini_lease::{
    LEASE_CANCEL_DIGEST_DOMAIN, LEASE_CANCEL_SIGNING_DOMAIN, LEASE_DELEGATE_DIGEST_DOMAIN,
    LEASE_DELEGATE_SIGNING_DOMAIN, LEASE_TOKEN_DIGEST_DOMAIN, LEASE_TOKEN_SIGNING_DOMAIN,
    LEASE_WIRE_VERSION, LeaseCancelled, LeaseCancelledRecord, LeaseDomain, LeaseError, LeaseFence,
    LeaseId, LeaseNegotiationPolicy, LeaseRequest, LeaseToken, LocalLeaseWindow,
    MAX_CANCEL_REASON_BYTES, MAX_DELEGATES_PER_LEASE, MAX_LEASE_TTL_MS, MAX_RENEW_BATCH_SIZE,
    MAX_RENEWAL_DELEGATION_DEPTH, MAX_RESOURCE_ID_BYTES, MAX_SCOPE_ID_BYTES, negotiate_lease,
    scope_digest_for,
};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn spec_table_jini_lease_constants_domains_and_ids() {
    assert_eq!(LEASE_WIRE_VERSION, 1);
    assert_eq!(MAX_RESOURCE_ID_BYTES, 256);
    assert_eq!(MAX_SCOPE_ID_BYTES, 256);
    assert_eq!(MAX_CANCEL_REASON_BYTES, 256);
    assert_eq!(MAX_RENEW_BATCH_SIZE, 256);
    assert_eq!(MAX_LEASE_TTL_MS, 365 * 24 * 60 * 60 * 1_000);
    assert_eq!(MAX_RENEWAL_DELEGATION_DEPTH, 8);
    assert_eq!(MAX_DELEGATES_PER_LEASE, 16);

    let domains: [&[u8]; 6] = [
        LEASE_TOKEN_SIGNING_DOMAIN,
        LEASE_CANCEL_SIGNING_DOMAIN,
        LEASE_DELEGATE_SIGNING_DOMAIN,
        LEASE_TOKEN_DIGEST_DOMAIN,
        LEASE_CANCEL_DIGEST_DOMAIN,
        LEASE_DELEGATE_DIGEST_DOMAIN,
    ];
    let mut seen = BTreeSet::new();
    for d in domains {
        assert!(d.ends_with(b"\0"), "domain must be NUL-terminated");
        assert!(seen.insert(d), "domains must be pairwise distinct");
    }

    assert_eq!(LeaseDomain::ALL.len(), 5);
    for (idx, dom) in LeaseDomain::ALL.iter().copied().enumerate() {
        let code = u8::try_from(idx + 1).unwrap();
        assert_eq!(dom.as_u8(), code);
        assert_eq!(LeaseDomain::from_u8(code), Some(dom));
        assert_eq!(LeaseDomain::parse_str(dom.as_str()).unwrap(), dom);
        assert_eq!(dom.to_string(), dom.as_str());
    }
    assert_eq!(LeaseDomain::from_u8(0), None);
    assert_eq!(LeaseDomain::from_u8(6), None);
    assert!(matches!(
        LeaseDomain::parse_str("unknown_domain"),
        Err(LeaseError::UnknownDomain(_))
    ));

    // Zero LeaseId rejected; derived IDs are non-zero and deterministic
    let zero = LeaseId::new([0u8; LeaseId::LEN]);
    assert!(zero.is_zero());
    assert!(zero.validate().is_err());

    let issuer_pk = signing_key(1).verifying_key().to_bytes();
    let id1 = LeaseId::derive_deterministic(&issuer_pk, LeaseDomain::WriteEpoch, "res-1", 42);
    let id2 = LeaseId::derive_deterministic(&issuer_pk, LeaseDomain::WriteEpoch, "res-1", 42);
    let id3 = LeaseId::derive_deterministic(&issuer_pk, LeaseDomain::WriteEpoch, "res-1", 43);
    assert!(!id1.is_zero());
    assert_eq!(id1, id2);
    assert_ne!(id1, id3);
    assert_eq!(id1.to_hex().len(), 32);

    // Scope digest length framing prevents boundary collisions
    let d_a = scope_digest_for(LeaseDomain::Capability, "a", "bc", b"x");
    let d_b = scope_digest_for(LeaseDomain::Capability, "ab", "c", b"x");
    assert_ne!(d_a, d_b);
}

#[test]
fn spec_table_jini_lease_local_window_and_fence_boundaries() {
    let win = LocalLeaseWindow::new(1_000, 500).unwrap();
    assert_eq!(win.granted_at_mono_ms(), 1_000);
    assert_eq!(win.granted_ttl_ms(), 500);
    assert_eq!(win.deadline_mono_ms(), 1_500);
    assert!(win.is_active_at(1_000));
    assert!(win.is_active_at(1_499));
    assert!(!win.is_active_at(1_500));
    assert!(!win.is_expired(1_499));
    assert!(win.is_expired(1_500));
    assert_eq!(win.remaining_ms(1_200), 300);
    assert_eq!(win.remaining_ms(1_500), 0);
    assert!(!win.needs_renewal(1_200, 200));
    assert!(win.needs_renewal(1_300, 200));

    // Zero TTL rejected
    assert!(LocalLeaseWindow::new(1_000, 0).is_err());

    // Fence monotonicity and stale rejection
    let mut fence = LeaseFence::new(0);
    assert_eq!(fence.active_epoch(), 0);
    assert_eq!(fence.peek_next_epoch().unwrap(), 1);
    assert_eq!(fence.next_epoch().unwrap(), 1);
    assert_eq!(fence.active_epoch(), 1);
    assert!(fence.check_epoch(1).is_ok());
    assert!(fence.check_epoch(0).is_err());
    assert!(fence.check_exact(1).is_ok());
    assert!(fence.check_exact(2).is_err());
    assert!(fence.advance_to(1).is_err());
    assert!(fence.advance_to(3).is_ok());
    assert!(fence.verify_and_accept(2).is_err());
    assert!(fence.verify_and_accept(5).is_ok());
    assert_eq!(fence.active_epoch(), 5);

    let max_fence = LeaseFence::new(u64::MAX);
    assert!(max_fence.peek_next_epoch().is_err());
}

#[test]
fn spec_table_jini_lease_negotiate_token_and_cancel_roundtrip() {
    let issuer = signing_key(10);
    let holder = signing_key(11);
    let rogue = signing_key(12);
    let issuer_pk = issuer.verifying_key().to_bytes();
    let holder_pk = holder.verifying_key().to_bytes();
    let rogue_pk = rogue.verifying_key().to_bytes();

    let lease_id = LeaseId::derive_deterministic(&issuer_pk, LeaseDomain::WorldSession, "w-1", 1);
    let scope_digest = scope_digest_for(LeaseDomain::WorldSession, "w-1", "sess-1", b"join");

    let req = LeaseRequest {
        lease_id,
        domain: LeaseDomain::WorldSession,
        resource_id: "w-1".to_owned(),
        scope_id: "sess-1".to_owned(),
        scope_digest,
        holder_pk,
        requested_ttl_ms: 60_000,
        renewable: true,
        renewer_delegate_pk: None,
    };

    let policy = LeaseNegotiationPolicy {
        max_ttl_ms: 10_000,
        max_renew_ttl_ms: 5_000,
        allow_renewal: true,
        allow_delegated_renewal: false,
        rtt_safety_margin_ms: 0,
    };

    let mut fence = LeaseFence::new(0);
    let grant = negotiate_lease(&req, issuer_pk, &mut fence, policy).unwrap();
    assert_eq!(grant.epoch, 1);
    assert_eq!(fence.active_epoch(), 1);
    assert_eq!(grant.granted_ttl_ms, 10_000);
    assert_eq!(grant.max_renew_ttl_ms, 5_000);

    // Failed negotiation leaves fence unchanged
    let mut bad_req = req.clone();
    bad_req.lease_id = LeaseId::new([0u8; 16]);
    assert!(negotiate_lease(&bad_req, issuer_pk, &mut fence, policy).is_err());
    assert_eq!(fence.active_epoch(), 1);

    // Sign, verify, and CBOR round-trip LeaseToken
    let token = LeaseToken::sign(grant, &issuer).unwrap();
    token.verify().unwrap();
    token.verify_from_issuer(&issuer_pk).unwrap();
    assert!(token.verify_from_issuer(&rogue_pk).is_err());

    let cbor = token.to_canonical_cbor().unwrap();
    let rt = LeaseToken::decode_and_verify(&cbor).unwrap();
    assert_eq!(rt, token);
    assert_eq!(rt.token_digest().unwrap(), token.token_digest().unwrap());

    let anchored = token.anchor_local(5_000).unwrap();
    assert_eq!(anchored.deadline_mono_ms(), 15_000);

    // Sign, verify_for_lease, and CBOR round-trip LeaseCancelled
    let cancel_rec = LeaseCancelledRecord {
        version: LEASE_WIRE_VERSION,
        lease_id,
        domain: LeaseDomain::WorldSession,
        resource_id: "w-1".to_owned(),
        issuer_pk,
        holder_pk,
        cancelled_by_pk: holder_pk,
        final_epoch: 1,
        reason: Some("graceful logout".to_owned()),
    };
    let cancelled = LeaseCancelled::sign(cancel_rec, &holder).unwrap();
    cancelled.verify().unwrap();
    cancelled.verify_for_lease(&token).unwrap();
    let cancel_bytes = cancelled.to_canonical_cbor().unwrap();
    let cancel_rt = LeaseCancelled::decode_and_verify(&cancel_bytes).unwrap();
    assert_eq!(cancel_rt, cancelled);
}
