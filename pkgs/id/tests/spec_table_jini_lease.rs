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
    LeaseGrant, LeaseId, LeaseNegotiationPolicy, LeaseRequest, LeaseToken, LocalLeaseWindow,
    MAX_CANCEL_REASON_BYTES, MAX_DELEGATES_PER_LEASE, MAX_LEASE_TTL_MS, MAX_RENEW_BATCH_SIZE,
    MAX_RENEWAL_DELEGATION_DEPTH, MAX_RESOURCE_ID_BYTES, MAX_SCOPE_ID_BYTES, negotiate_lease,
    negotiate_lease_at_epoch, scope_digest_for, verify_ed25519_strict, verify_lease_public_key,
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

use ed25519_dalek::Signer;
fn key_from_seed(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}
fn sample_request(
    issuer_pk: &[u8; 32],
    holder_pk: [u8; 32],
    requested_ttl_ms: u64,
) -> LeaseRequest {
    let lease_id =
        LeaseId::derive_deterministic(issuer_pk, LeaseDomain::Capability, "res/alpha", 1);
    let scope_digest = scope_digest_for(
        LeaseDomain::Capability,
        "res/alpha",
        "scope/read",
        b"payload-v1",
    );
    LeaseRequest {
        lease_id,
        domain: LeaseDomain::Capability,
        resource_id: "res/alpha".to_owned(),
        scope_id: "scope/read".to_owned(),
        scope_digest,
        holder_pk,
        requested_ttl_ms,
        renewable: true,
        renewer_delegate_pk: None,
    }
}
#[test]
fn constants_and_domain_separators_are_pinned() {
    assert_eq!(LEASE_WIRE_VERSION, 1);
    assert_eq!(MAX_RESOURCE_ID_BYTES, 256);
    assert_eq!(MAX_SCOPE_ID_BYTES, 256);
    assert_eq!(MAX_CANCEL_REASON_BYTES, 256);
    assert_eq!(MAX_RENEW_BATCH_SIZE, 256);
    assert_eq!(MAX_LEASE_TTL_MS, 365 * 24 * 60 * 60 * 1_000);
    assert_eq!(MAX_RENEWAL_DELEGATION_DEPTH, 8);
    assert_eq!(MAX_DELEGATES_PER_LEASE, 16);

    let domains = [
        LEASE_TOKEN_SIGNING_DOMAIN,
        LEASE_CANCEL_SIGNING_DOMAIN,
        LEASE_DELEGATE_SIGNING_DOMAIN,
        LEASE_TOKEN_DIGEST_DOMAIN,
        LEASE_CANCEL_DIGEST_DOMAIN,
        LEASE_DELEGATE_DIGEST_DOMAIN,
    ];
    for (i, a) in domains.iter().enumerate() {
        assert!(!a.is_empty());
        for (j, b) in domains.iter().enumerate() {
            if i != j {
                assert_ne!(a, b, "domain separators must be pairwise distinct");
            }
        }
    }
}
#[test]
fn lease_domain_table_round_trips_wire_codes_and_strings() {
    let table = [
        (LeaseDomain::Capability, 1_u8, "capability"),
        (LeaseDomain::GrantHold, 2_u8, "grant_hold"),
        (LeaseDomain::WorldSession, 3_u8, "world_session"),
        (LeaseDomain::WriteEpoch, 4_u8, "write_epoch"),
        (LeaseDomain::NamespaceReg, 5_u8, "namespace_reg"),
    ];
    assert_eq!(LeaseDomain::ALL.len(), table.len());

    for (domain, code, wire) in table {
        assert_eq!(domain.as_u8(), code);
        assert_eq!(LeaseDomain::from_u8(code), Some(domain));
        assert_eq!(domain.as_str(), wire);
        assert_eq!(domain.to_string(), wire);
        assert_eq!(LeaseDomain::parse_str(wire).unwrap(), domain);
    }

    for invalid_code in [0_u8, 6, 99, 255] {
        assert_eq!(LeaseDomain::from_u8(invalid_code), None);
    }
    for invalid_wire in ["", "CAPABILITY", "grant-hold", "unknown"] {
        assert!(matches!(
            LeaseDomain::parse_str(invalid_wire),
            Err(LeaseError::UnknownDomain(_))
        ));
    }
}
#[test]
fn lease_id_validation_and_deterministic_derivation() {
    assert_eq!(LeaseId::LEN, 16);
    let zero = LeaseId::new([0_u8; 16]);
    assert!(zero.is_zero());
    assert!(matches!(zero.validate(), Err(LeaseError::ZeroLeaseId)));

    let issuer_a = key_from_seed(11).verifying_key().to_bytes();
    let issuer_b = key_from_seed(12).verifying_key().to_bytes();

    let id_1 = LeaseId::derive_deterministic(&issuer_a, LeaseDomain::WriteEpoch, "doc/1", 1);
    let id_1_dup = LeaseId::derive_deterministic(&issuer_a, LeaseDomain::WriteEpoch, "doc/1", 1);
    let id_nonce = LeaseId::derive_deterministic(&issuer_a, LeaseDomain::WriteEpoch, "doc/1", 2);
    let id_domain = LeaseId::derive_deterministic(&issuer_a, LeaseDomain::Capability, "doc/1", 1);
    let id_res = LeaseId::derive_deterministic(&issuer_a, LeaseDomain::WriteEpoch, "doc/2", 1);
    let id_issuer = LeaseId::derive_deterministic(&issuer_b, LeaseDomain::WriteEpoch, "doc/1", 1);

    assert_eq!(id_1, id_1_dup);
    assert!(!id_1.is_zero());
    assert!(id_1.validate().is_ok());
    assert_eq!(id_1.as_bytes().len(), 16);
    assert_eq!(id_1.to_hex().len(), 32);
    assert!(
        id_1.to_hex()
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    );

    for other in [id_nonce, id_domain, id_res, id_issuer] {
        assert_ne!(id_1, other);
    }
}
#[test]
fn scope_digest_is_deterministic_and_input_sensitive() {
    let base = scope_digest_for(LeaseDomain::Capability, "res/a", "scope/1", b"body");
    let same = scope_digest_for(LeaseDomain::Capability, "res/a", "scope/1", b"body");
    assert_eq!(base, same);

    assert_ne!(
        base,
        scope_digest_for(LeaseDomain::GrantHold, "res/a", "scope/1", b"body")
    );
    assert_ne!(
        base,
        scope_digest_for(LeaseDomain::Capability, "res/b", "scope/1", b"body")
    );
    assert_ne!(
        base,
        scope_digest_for(LeaseDomain::Capability, "res/a", "scope/2", b"body")
    );
    assert_ne!(
        base,
        scope_digest_for(LeaseDomain::Capability, "res/a", "scope/1", b"body2")
    );
}
#[test]
fn local_lease_window_boundary_and_renewal_table() {
    assert!(matches!(
        LocalLeaseWindow::new(1_000, 0),
        Err(LeaseError::ZeroTtl)
    ));

    let win = LocalLeaseWindow::new(1_000, 5_000).unwrap();
    assert!(win.validate().is_ok());
    assert_eq!(win.granted_at_mono_ms(), 1_000);
    assert_eq!(win.granted_ttl_ms(), 5_000);
    assert_eq!(win.deadline_mono_ms(), 6_000);

    let time_cases = [
        (1_000_u64, true, false, 5_000_u64, false),
        (4_999_u64, true, false, 1_001_u64, false),
        (5_000_u64, true, false, 1_000_u64, true),
        (5_999_u64, true, false, 1_u64, true),
        (6_000_u64, false, true, 0_u64, true),
        (9_000_u64, false, true, 0_u64, true),
    ];
    for (now, active, expired, remaining, needs_renew_at_1000_margin) in time_cases {
        assert_eq!(win.is_active_at(now), active, "active at {now}");
        assert_eq!(win.is_expired(now), expired, "expired at {now}");
        assert_eq!(win.remaining_ms(now), remaining, "remaining at {now}");
        assert_eq!(
            win.needs_renewal(now, 1_000),
            needs_renew_at_1000_margin,
            "needs_renewal at {now}"
        );
    }

    let bad_window = LocalLeaseWindow {
        granted_at_mono_ms: 1_000,
        granted_ttl_ms: 5_000,
        deadline_mono_ms: 5_999,
    };
    assert!(matches!(
        bad_window.validate(),
        Err(LeaseError::InvalidLeaseWindow)
    ));

    assert!(matches!(
        win.renew_window(3_000, 999),
        Err(LeaseError::MonotonicClockRegression { .. })
    ));
    let renewed = win.renew_window(3_000, 4_000).unwrap();
    assert_eq!(renewed.granted_at_mono_ms(), 4_000);
    assert_eq!(renewed.deadline_mono_ms(), 7_000);
}
#[test]
fn lease_fence_monotonic_progression_and_checks() {
    let mut fence = LeaseFence::new(1);
    assert_eq!(fence.active_epoch(), 1);
    assert_eq!(fence.peek_next_epoch().unwrap(), 2);

    assert!(matches!(
        fence.check_epoch(0),
        Err(LeaseError::InvalidEpoch)
    ));
    assert!(fence.check_epoch(1).is_ok());
    assert!(fence.check_epoch(5).is_ok());
    assert!(fence.check_exact(1).is_ok());
    assert!(matches!(
        fence.check_exact(2),
        Err(LeaseError::FutureEpoch {
            presented: 2,
            active: 1
        })
    ));

    assert_eq!(fence.next_epoch().unwrap(), 2);
    assert_eq!(fence.active_epoch(), 2);
    assert!(matches!(
        fence.check_epoch(1),
        Err(LeaseError::StaleEpoch {
            presented: 1,
            active: 2
        })
    ));
    assert!(matches!(
        fence.check_exact(1),
        Err(LeaseError::StaleEpoch {
            presented: 1,
            active: 2
        })
    ));

    fence.advance_to(10).unwrap();
    assert_eq!(fence.active_epoch(), 10);
    assert!(matches!(
        fence.advance_to(10),
        Err(LeaseError::StaleEpoch { .. })
    ));

    fence.verify_and_accept(12).unwrap();
    assert_eq!(fence.active_epoch(), 12);
    assert!(matches!(
        fence.verify_and_accept(11),
        Err(LeaseError::StaleEpoch { .. })
    ));

    let mut max_fence = LeaseFence::new(u64::MAX);
    assert!(matches!(
        max_fence.peek_next_epoch(),
        Err(LeaseError::EpochOverflow {
            current_epoch: u64::MAX
        })
    ));
    assert!(matches!(
        max_fence.next_epoch(),
        Err(LeaseError::EpochOverflow {
            current_epoch: u64::MAX
        })
    ));
}
#[test]
fn negotiation_policy_clamping_rtt_margin_and_grant_cbor_round_trip() {
    let issuer_key = key_from_seed(21);
    let issuer_pk = issuer_key.verifying_key().to_bytes();
    let holder_pk = key_from_seed(22).verifying_key().to_bytes();

    assert!(LeaseNegotiationPolicy::simple(60_000).validate().is_ok());
    let zero_policy = LeaseNegotiationPolicy::simple(0);
    assert!(matches!(
        zero_policy.validate(),
        Err(LeaseError::ZeroMaxTtl)
    ));
    let huge_policy = LeaseNegotiationPolicy::simple(MAX_LEASE_TTL_MS + 1);
    assert!(matches!(
        huge_policy.validate(),
        Err(LeaseError::TtlExceedsProtocolLimit { .. })
    ));

    let policy = LeaseNegotiationPolicy {
        max_ttl_ms: 30_000,
        max_renew_ttl_ms: 15_000,
        allow_renewal: true,
        allow_delegated_renewal: false,
        rtt_safety_margin_ms: 500,
    };
    let req_any = sample_request(&issuer_pk, holder_pk, u64::MAX);
    let grant = negotiate_lease_at_epoch(&req_any, issuer_pk, 1, policy).unwrap();
    assert_eq!(grant.version, LEASE_WIRE_VERSION);
    assert_eq!(grant.epoch, 1);
    assert_eq!(grant.granted_ttl_ms, 29_500);
    assert!(grant.renewable);
    assert_eq!(grant.max_renew_ttl_ms, 15_000);
    assert!(grant.validate().is_ok());

    let encoded = grant.to_canonical_cbor().unwrap();
    let decoded = LeaseGrant::decode_canonical(&encoded).unwrap();
    assert_eq!(decoded, grant);

    assert!(matches!(
        negotiate_lease_at_epoch(&req_any, issuer_pk, 0, policy),
        Err(LeaseError::InvalidEpoch)
    ));

    let req_tiny = sample_request(&issuer_pk, holder_pk, 500);
    assert!(matches!(
        negotiate_lease_at_epoch(&req_tiny, issuer_pk, 1, policy),
        Err(LeaseError::TtlExhaustedByRttMargin {
            clamped_ttl_ms: 500,
            rtt_safety_margin_ms: 500
        })
    ));

    let mut fence = LeaseFence::new(4);
    let grant_via_fence = negotiate_lease(&req_any, issuer_pk, &mut fence, policy).unwrap();
    assert_eq!(grant_via_fence.epoch, 5);
    assert_eq!(fence.active_epoch(), 5);

    let mut bad_grant = grant.clone();
    bad_grant.version = 99;
    assert!(matches!(
        bad_grant.validate(),
        Err(LeaseError::UnsupportedVersion { found: 99 })
    ));

    let mut inconsistent = grant;
    inconsistent.renewable = false;
    inconsistent.max_renew_ttl_ms = 1_000;
    assert!(matches!(
        inconsistent.validate(),
        Err(LeaseError::InconsistentRenewability)
    ));
}
#[test]
fn ed25519_public_key_and_strict_signature_helpers() {
    let signing_key = key_from_seed(33);
    let pk = signing_key.verifying_key().to_bytes();
    assert!(verify_lease_public_key(&pk, "issuer_pk").is_ok());

    let msg = b"jini-lease-strict-sig-test";
    let sig = signing_key.sign(msg).to_bytes();
    assert!(verify_ed25519_strict(&pk, "issuer_pk", msg, &sig).is_ok());
    assert!(matches!(
        verify_ed25519_strict(&pk, "issuer_pk", b"tampered", &sig),
        Err(LeaseError::InvalidSignature)
    ));
}
