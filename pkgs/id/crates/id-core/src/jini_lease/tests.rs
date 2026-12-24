//! Comprehensive unit, adversarial, and `proptest!` suites for [`super`].
//!
//! Covers all 12 unit categories (`U1..U12`), all 6 property tests (`P1..P6`),
//! and kills all 12 targeted mutants (`M1..M12`).

use curve25519_dalek::Scalar;
use curve25519_dalek::constants::{ED25519_BASEPOINT_POINT, EIGHT_TORSION};
use curve25519_dalek::edwards::CompressedEdwardsY;
use ed25519_dalek::{Signature, Signer as _, SigningKey, Verifier as _};
use proptest::prelude::*;
use sha2::{Digest as _, Sha512};

use crate::canonical_cbor::{CborError, Value, decode_canonical, encode_canonical};
use crate::test_forgeries::{IDENTITY_KEY, identity_forgery, with_non_canonical_s};

use super::*;

fn key_from_seed(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn sample_request(holder_pk: [u8; 32], nonce: u64, issuer_pk: [u8; 32]) -> LeaseRequest {
    let lease_id = LeaseId::derive_deterministic(
        &issuer_pk,
        LeaseDomain::Capability,
        "world://alpha/cap",
        nonce,
    );
    LeaseRequest {
        lease_id,
        domain: LeaseDomain::Capability,
        resource_id: "world://alpha/cap".to_owned(),
        scope_id: "tenant-alpha/read".to_owned(),
        scope_digest: scope_digest_for(
            LeaseDomain::Capability,
            "world://alpha/cap",
            "tenant-alpha/read",
            b"scope-payload",
        ),
        holder_pk,
        requested_ttl_ms: 60_000,
        renewable: true,
        renewer_delegate_pk: None,
    }
}

fn non_canonical_edwards_point() -> [u8; 32] {
    // Find a 32-byte y >= p = 2^255 - 19 that decompresses to a point whose
    // canonical re-compression differs from the raw bytes.
    for low in 0xed_u8..=0xff {
        let mut candidate = [0xff_u8; 32];
        candidate[0] = low;
        candidate[31] = 0x7f;
        if let Some(pt) = CompressedEdwardsY(candidate).decompress()
            && pt.compress().to_bytes() != candidate
        {
            return candidate;
        }
    }
    // Fallback: y = p + 1 (low byte 0xee, all middle 0xff, top 0x7f).
    let mut fallback = [0xff_u8; 32];
    fallback[0] = 0xee;
    fallback[31] = 0x7f;
    fallback
}

fn assemble_domain_bytes(domain: &[u8], body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(domain.len() + body.len());
    out.extend_from_slice(domain);
    out.extend_from_slice(body);
    out
}

fn expected_domain_blake3(domain: &[u8], cbor: &[u8]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(domain);
    hasher.update(cbor);
    *hasher.finalize().as_bytes()
}

// ---------------------------------------------------------------------------
// U1: LeaseDomain wire tags and discriminants
// ---------------------------------------------------------------------------

#[test]
fn lease_domain_wire_tags_and_discriminants_roundtrip() {
    assert_eq!(LeaseDomain::ALL.len(), 5);
    for (idx, domain) in LeaseDomain::ALL.into_iter().enumerate() {
        let code = u8::try_from(idx + 1).unwrap();
        assert_eq!(domain.as_u8(), code);
        assert_eq!(LeaseDomain::from_u8(code), Some(domain));
        assert_eq!(LeaseDomain::parse_str(domain.as_str()).unwrap(), domain);
        assert_eq!(format!("{domain}"), domain.as_str());
        let json = serde_json::to_string(&domain).unwrap();
        let back: LeaseDomain = serde_json::from_str(&json).unwrap();
        assert_eq!(back, domain);
    }
    assert_eq!(LeaseDomain::from_u8(0), None);
    assert_eq!(LeaseDomain::from_u8(6), None);
    assert_eq!(LeaseDomain::from_u8(u8::MAX), None);

    for bad in ["", "local_owner", "local_petname", "CAPABILITY", "unknown"] {
        assert_eq!(
            LeaseDomain::parse_str(bad),
            Err(LeaseError::UnknownDomain(bad.to_owned()))
        );
    }
}

// ---------------------------------------------------------------------------
// U2: LeaseId zero rejection & deterministic derivation
// ---------------------------------------------------------------------------

#[test]
fn lease_id_zero_rejected_and_deterministic_derivation() {
    let zero = LeaseId::new([0u8; 16]);
    assert!(zero.is_zero());
    assert_eq!(zero.validate(), Err(LeaseError::ZeroLeaseId));

    let issuer = key_from_seed(1).verifying_key().to_bytes();
    let id1 = LeaseId::derive_deterministic(&issuer, LeaseDomain::Capability, "res-a", 1);
    let id2 = LeaseId::derive_deterministic(&issuer, LeaseDomain::Capability, "res-a", 1);
    let id3 = LeaseId::derive_deterministic(&issuer, LeaseDomain::Capability, "res-a", 2);
    let id4 = LeaseId::derive_deterministic(&issuer, LeaseDomain::GrantHold, "res-a", 1);

    assert!(!id1.is_zero());
    assert!(id1.validate().is_ok());
    assert_eq!(id1, id2);
    assert_ne!(id1, id3);
    assert_ne!(id1, id4);
    assert_eq!(id1.to_hex().len(), 32);
    assert_eq!(format!("{id1}"), id1.to_hex());
    assert!(format!("{id1:?}").contains(&id1.to_hex()));

    // Domain separation in scope_digest_for.
    let d1 = scope_digest_for(LeaseDomain::Capability, "r", "s", b"p");
    let d2 = scope_digest_for(LeaseDomain::WriteEpoch, "r", "s", b"p");
    let d3 = scope_digest_for(LeaseDomain::Capability, "r", "s", b"q");
    assert_ne!(d1, d2);
    assert_ne!(d1, d3);
}

// ---------------------------------------------------------------------------
// U3: Single-round negotiation clamping, RTT margin & fail-closed rejections
// ---------------------------------------------------------------------------

#[test]
fn negotiate_lease_clamping_rtt_margin_and_fail_closed_rejections() {
    let issuer = key_from_seed(10);
    let holder = key_from_seed(11);
    let delegate = key_from_seed(12);
    let issuer_pk = issuer.verifying_key().to_bytes();
    let holder_pk = holder.verifying_key().to_bytes();
    let delegate_pk = delegate.verifying_key().to_bytes();

    // Clamping: requested > max_ttl_ms clamps to max_ttl_ms.
    let mut fence = LeaseFence::new(0);
    let mut req = sample_request(holder_pk, 1, issuer_pk);
    req.requested_ttl_ms = 500_000;
    let grant = negotiate_lease(
        &req,
        issuer_pk,
        &mut fence,
        LeaseNegotiationPolicy::simple(60_000),
    )
    .unwrap();
    assert_eq!(grant.granted_ttl_ms, 60_000);
    assert_eq!(grant.epoch, 1);
    assert_eq!(fence.active_epoch(), 1);

    // Jini Lease.ANY (u64::MAX) clamps cleanly to max_ttl_ms minus RTT margin.
    req.requested_ttl_ms = u64::MAX;
    let policy_rtt = LeaseNegotiationPolicy {
        max_ttl_ms: 30_000,
        max_renew_ttl_ms: 20_000,
        allow_renewal: true,
        allow_delegated_renewal: true,
        rtt_safety_margin_ms: 500,
    };
    let grant2 = negotiate_lease(&req, issuer_pk, &mut fence, policy_rtt).unwrap();
    assert_eq!(grant2.granted_ttl_ms, 29_500);
    assert_eq!(grant2.max_renew_ttl_ms, 20_000);
    assert_eq!(grant2.epoch, 2);
    assert_eq!(fence.active_epoch(), 2);

    // Every fail-closed rejection must leave `fence` completely unmutated (kills M12).
    let before_epoch = fence.active_epoch();

    // Zero requested TTL.
    let mut bad = req.clone();
    bad.requested_ttl_ms = 0;
    assert_eq!(
        negotiate_lease(
            &bad,
            issuer_pk,
            &mut fence,
            LeaseNegotiationPolicy::simple(60_000)
        ),
        Err(LeaseError::ZeroTtl)
    );
    assert_eq!(fence.active_epoch(), before_epoch);

    // Zero policy max TTL.
    assert_eq!(
        negotiate_lease(
            &req,
            issuer_pk,
            &mut fence,
            LeaseNegotiationPolicy::simple(0)
        ),
        Err(LeaseError::ZeroMaxTtl)
    );
    assert_eq!(fence.active_epoch(), before_epoch);

    // Policy max TTL > MAX_LEASE_TTL_MS.
    assert_eq!(
        negotiate_lease(
            &req,
            issuer_pk,
            &mut fence,
            LeaseNegotiationPolicy::simple(MAX_LEASE_TTL_MS + 1)
        ),
        Err(LeaseError::TtlExceedsProtocolLimit {
            ttl_ms: MAX_LEASE_TTL_MS + 1,
            max_ms: MAX_LEASE_TTL_MS,
        })
    );
    assert_eq!(fence.active_epoch(), before_epoch);

    // RTT margin exhaustion.
    let mut tight = req.clone();
    tight.requested_ttl_ms = 500;
    assert_eq!(
        negotiate_lease(&tight, issuer_pk, &mut fence, policy_rtt),
        Err(LeaseError::TtlExhaustedByRttMargin {
            clamped_ttl_ms: 500,
            rtt_safety_margin_ms: 500,
        })
    );
    assert_eq!(fence.active_epoch(), before_epoch);

    // Zero LeaseId.
    let mut zero_id = req.clone();
    zero_id.lease_id = LeaseId([0u8; 16]);
    assert_eq!(
        negotiate_lease(
            &zero_id,
            issuer_pk,
            &mut fence,
            LeaseNegotiationPolicy::simple(60_000)
        ),
        Err(LeaseError::ZeroLeaseId)
    );
    assert_eq!(fence.active_epoch(), before_epoch);

    // Bad resource_id & scope_id (empty, whitespace, NUL, 257 bytes).
    for bad_label in ["", "   ", "bad\0id", &"x".repeat(MAX_RESOURCE_ID_BYTES + 1)] {
        let mut r = req.clone();
        r.resource_id = bad_label.to_owned();
        assert!(matches!(
            negotiate_lease(
                &r,
                issuer_pk,
                &mut fence,
                LeaseNegotiationPolicy::simple(60_000)
            ),
            Err(LeaseError::InvalidField {
                field: "resource_id",
                ..
            })
        ));
        assert_eq!(fence.active_epoch(), before_epoch);

        let mut s = req.clone();
        s.scope_id = bad_label.to_owned();
        assert!(matches!(
            negotiate_lease(
                &s,
                issuer_pk,
                &mut fence,
                LeaseNegotiationPolicy::simple(60_000)
            ),
            Err(LeaseError::InvalidField {
                field: "scope_id",
                ..
            })
        ));
        assert_eq!(fence.active_epoch(), before_epoch);
    }

    // Disallowed delegate.
    let mut with_del = req.clone();
    with_del.renewer_delegate_pk = Some(delegate_pk);
    let no_del_policy = LeaseNegotiationPolicy {
        allow_delegated_renewal: false,
        ..LeaseNegotiationPolicy::simple(60_000)
    };
    assert_eq!(
        negotiate_lease(&with_del, issuer_pk, &mut fence, no_del_policy),
        Err(LeaseError::DelegatedRenewalNotAllowed)
    );
    assert_eq!(fence.active_epoch(), before_epoch);

    // Weak issuer / holder / delegate key rejected.
    assert_eq!(
        negotiate_lease(
            &req,
            IDENTITY_KEY,
            &mut fence,
            LeaseNegotiationPolicy::simple(60_000)
        ),
        Err(LeaseError::WeakKey { field: "issuer_pk" })
    );
    assert_eq!(fence.active_epoch(), before_epoch);

    // Saturated fence at u64::MAX fails closed without mutating.
    let mut max_fence = LeaseFence::new(u64::MAX);
    assert_eq!(
        negotiate_lease(
            &req,
            issuer_pk,
            &mut max_fence,
            LeaseNegotiationPolicy::simple(60_000)
        ),
        Err(LeaseError::EpochOverflow {
            current_epoch: u64::MAX
        })
    );
    assert_eq!(max_fence.active_epoch(), u64::MAX);
}

// ---------------------------------------------------------------------------
// U4: Zero wall-clock timestamps on wire & +/- 24h clock skew immunity
// ---------------------------------------------------------------------------

fn collect_cbor_keys(val: &Value, out: &mut Vec<String>) {
    if let Value::Map(entries) = val {
        for (k, v) in entries {
            if let Value::Text(name) = k {
                out.push(name.clone());
            }
            collect_cbor_keys(v, out);
        }
    }
}

#[test]
fn wire_format_has_zero_wall_clock_timestamps_and_clock_skew_immunity() {
    let issuer = key_from_seed(20);
    let holder = key_from_seed(21);
    let relay = key_from_seed(22);
    let issuer_pk = issuer.verifying_key().to_bytes();
    let holder_pk = holder.verifying_key().to_bytes();
    let relay_pk = relay.verifying_key().to_bytes();

    let mut fence = LeaseFence::new(0);
    let req = sample_request(holder_pk, 7, issuer_pk);
    let grant = negotiate_lease(
        &req,
        issuer_pk,
        &mut fence,
        LeaseNegotiationPolicy::simple(60_000),
    )
    .unwrap();
    let token = LeaseToken::sign(grant, &issuer).unwrap();
    let delegate =
        LeaseRenewalDelegate::sign_root(&token, relay_pk, 30_000, 120_000, &holder).unwrap();
    let cancel = LeaseCancelled::sign(
        LeaseCancelledRecord {
            version: LEASE_WIRE_VERSION,
            lease_id: token.lease_id(),
            domain: token.domain(),
            resource_id: token.grant.resource_id.clone(),
            issuer_pk,
            holder_pk,
            cancelled_by_pk: issuer_pk,
            final_epoch: 2,
            reason: Some("graceful shutdown".to_owned()),
        },
        &issuer,
    )
    .unwrap();

    let forbidden_substrings = [
        "timestamp",
        "unix",
        "expires_at",
        "issued_at",
        "wall",
        "utc",
        "clock",
        "time_ms",
    ];
    for wire_bytes in [
        token.to_canonical_cbor().unwrap(),
        delegate.to_canonical_cbor().unwrap(),
        cancel.to_canonical_cbor().unwrap(),
    ] {
        let decoded = decode_canonical(&wire_bytes).unwrap();
        let mut keys = Vec::new();
        collect_cbor_keys(&decoded, &mut keys);
        assert_ne!(keys.len(), 0);
        for key in keys {
            for forbidden in forbidden_substrings {
                assert!(
                    !key.contains(forbidden),
                    "forbidden wall-clock key `{key}` found on wire"
                );
            }
        }
    }

    // Peer A clock is skewed +24h ahead; Peer B clock is -24h behind (delta = 48h).
    let day_ms: u64 = 86_400_000;
    let clock_ahead_base: u64 = 10 * day_ms + day_ms;
    let clock_behind_base: u64 = 10 * day_ms - day_ms;

    let wire = token.to_canonical_cbor().unwrap();
    let parsed_a = LeaseToken::decode_and_verify(&wire).unwrap();
    let parsed_b = LeaseToken::decode_and_verify(&wire).unwrap();

    let win_a = parsed_a.anchor_local(clock_ahead_base).unwrap();
    let win_b = parsed_b.anchor_local(clock_behind_base).unwrap();

    for elapsed in [0_u64, 1, 29_999, 30_000, 59_999, 60_000, 60_001, 120_000] {
        assert_eq!(
            win_a.is_expired(clock_ahead_base + elapsed),
            win_b.is_expired(clock_behind_base + elapsed)
        );
        assert_eq!(
            win_a.remaining_ms(clock_ahead_base + elapsed),
            win_b.remaining_ms(clock_behind_base + elapsed)
        );
        assert_eq!(
            win_a.needs_renewal(clock_ahead_base + elapsed, 5_000),
            win_b.needs_renewal(clock_behind_base + elapsed, 5_000)
        );
    }
}

// ---------------------------------------------------------------------------
// U5: LocalLeaseWindow boundaries, saturation, clamping & regression
// ---------------------------------------------------------------------------

#[test]
fn local_lease_window_boundaries_saturation_and_regression() {
    assert_eq!(LocalLeaseWindow::new(1_000, 0), Err(LeaseError::ZeroTtl));

    let win = LocalLeaseWindow::new(1_000, 5_000).unwrap();
    assert_eq!(win.validate(), Ok(()));
    assert_eq!(win.granted_at_mono_ms(), 1_000);
    assert_eq!(win.granted_ttl_ms(), 5_000);
    assert_eq!(win.deadline_mono_ms(), 6_000);

    // Half-open [1_000, 6_000) boundary (kills M2).
    assert!(win.is_active_at(1_000));
    assert!(!win.is_expired(1_000));
    assert_eq!(win.remaining_ms(1_000), 5_000);

    assert!(win.is_active_at(5_999));
    assert!(!win.is_expired(5_999));
    assert_eq!(win.remaining_ms(5_999), 1);

    assert!(!win.is_active_at(6_000));
    assert!(win.is_expired(6_000));
    assert_eq!(win.remaining_ms(6_000), 0);

    // Backward clock cannot inflate remaining_ms above granted_ttl_ms.
    assert!(!win.is_active_at(500));
    assert_eq!(win.remaining_ms(500), 5_000);

    // needs_renewal exact threshold + u64::MAX overflow safety.
    assert!(!win.needs_renewal(1_000, 4_999));
    assert!(win.needs_renewal(1_000, 5_000));
    assert!(win.needs_renewal(5_000, 1_000));
    assert!(!win.needs_renewal(5_999, 0));
    assert!(win.needs_renewal(6_000, 0));
    assert!(win.needs_renewal(1_000, u64::MAX));

    // Saturating deadline near u64::MAX.
    let sat = LocalLeaseWindow::new(u64::MAX - 10, 100).unwrap();
    assert_eq!(sat.deadline_mono_ms(), u64::MAX);
    assert!(!sat.is_expired(u64::MAX - 1));
    assert!(sat.is_expired(u64::MAX));
    assert_eq!(sat.validate(), Ok(()));

    // Tampered deadline fails validate().
    let bad_win = LocalLeaseWindow {
        granted_at_mono_ms: 1_000,
        granted_ttl_ms: 5_000,
        deadline_mono_ms: 9_999,
    };
    assert_eq!(bad_win.validate(), Err(LeaseError::InvalidLeaseWindow));

    // Monotonic clock regression on renew_window.
    assert_eq!(
        win.renew_window(5_000, 999),
        Err(LeaseError::MonotonicClockRegression {
            anchor_mono_ms: 1_000,
            now_mono_ms: 999,
        })
    );
    let renewed = win.renew_window(3_000, 4_000).unwrap();
    assert_eq!(renewed.granted_at_mono_ms(), 4_000);
    assert_eq!(renewed.deadline_mono_ms(), 7_000);
}

// ---------------------------------------------------------------------------
// U6: LeaseFence monotonicity, stale rejection & u64::MAX overflow
// ---------------------------------------------------------------------------

#[test]
fn lease_fence_monotonicity_stale_rejection_and_u64_max_overflow() {
    let mut fence = LeaseFence::new(0);
    assert_eq!(fence.active_epoch(), 0);
    assert_eq!(fence.check_epoch(0), Err(LeaseError::InvalidEpoch));
    assert_eq!(fence.check_exact(0), Err(LeaseError::InvalidEpoch));
    assert_eq!(fence.advance_to(0), Err(LeaseError::InvalidEpoch));

    assert_eq!(fence.next_epoch(), Ok(1));
    assert_eq!(fence.active_epoch(), 1);
    assert_eq!(fence.check_epoch(1), Ok(()));
    assert_eq!(fence.check_exact(1), Ok(()));
    assert_eq!(
        fence.check_exact(2),
        Err(LeaseError::FutureEpoch {
            presented: 2,
            active: 1,
        })
    );

    assert_eq!(fence.advance_to(5), Ok(()));
    assert_eq!(
        fence.check_epoch(4),
        Err(LeaseError::StaleEpoch {
            presented: 4,
            active: 5,
        })
    );
    assert_eq!(
        fence.advance_to(5),
        Err(LeaseError::StaleEpoch {
            presented: 5,
            active: 5,
        })
    );

    // verify_and_accept ratchets forward and rejects old epochs.
    assert_eq!(fence.verify_and_accept(5), Ok(()));
    assert_eq!(fence.verify_and_accept(8), Ok(()));
    assert_eq!(fence.active_epoch(), 8);
    assert_eq!(
        fence.verify_and_accept(7),
        Err(LeaseError::StaleEpoch {
            presented: 7,
            active: 8,
        })
    );

    // u64::MAX fails closed (kills M3).
    let mut max_fence = LeaseFence::new(u64::MAX);
    assert_eq!(
        max_fence.peek_next_epoch(),
        Err(LeaseError::EpochOverflow {
            current_epoch: u64::MAX
        })
    );
    assert_eq!(
        max_fence.next_epoch(),
        Err(LeaseError::EpochOverflow {
            current_epoch: u64::MAX
        })
    );
    assert_eq!(max_fence.active_epoch(), u64::MAX);
}

// ---------------------------------------------------------------------------
// U7: Canonical CBOR strict decoding & tamper detection
// ---------------------------------------------------------------------------

#[test]
fn canonical_cbor_strict_decoding_and_tamper_detection() {
    let issuer = key_from_seed(30);
    let holder = key_from_seed(31);
    let relay = key_from_seed(32);
    let issuer_pk = issuer.verifying_key().to_bytes();
    let holder_pk = holder.verifying_key().to_bytes();
    let relay_pk = relay.verifying_key().to_bytes();

    let mut fence = LeaseFence::new(0);
    let req = sample_request(holder_pk, 10, issuer_pk);
    let grant = negotiate_lease(
        &req,
        issuer_pk,
        &mut fence,
        LeaseNegotiationPolicy::simple(60_000),
    )
    .unwrap();
    let token = LeaseToken::sign(grant, &issuer).unwrap();
    let token_bytes = token.to_canonical_cbor().unwrap();
    let decoded = LeaseToken::decode_and_verify(&token_bytes).unwrap();
    assert_eq!(decoded, token);
    assert_eq!(decoded.to_canonical_cbor().unwrap(), token_bytes);

    // Trailing bytes rejected.
    let mut trailing = token_bytes.clone();
    trailing.push(0x00);
    assert_eq!(
        LeaseToken::decode_canonical(&trailing),
        Err(LeaseError::Cbor(CborError::TrailingBytes))
    );

    // Non-shortest integer (0x18 0x01 for 1) rejected.
    let non_shortest = vec![0xa1, 0x61, b'v', 0x18, 0x01];
    assert_eq!(
        LeaseGrant::decode_canonical(&non_shortest),
        Err(LeaseError::Cbor(CborError::NonShortestForm))
    );

    // Indefinite-length map rejected.
    let indef = vec![0xbf, 0xff];
    assert_eq!(
        LeaseGrant::decode_canonical(&indef),
        Err(LeaseError::Cbor(CborError::IndefiniteLength))
    );

    // Duplicate key rejected.
    let dup = vec![0xa2, 0x61, b'a', 0x01, 0x61, b'a', 0x02];
    assert_eq!(
        LeaseGrant::decode_canonical(&dup),
        Err(LeaseError::Cbor(CborError::DuplicateKey))
    );

    // Out-of-order keys rejected ("b" before "a").
    let out_of_order = vec![0xa2, 0x61, b'b', 0x01, 0x61, b'a', 0x02];
    assert_eq!(
        LeaseGrant::decode_canonical(&out_of_order),
        Err(LeaseError::Cbor(CborError::KeysOutOfOrder))
    );

    // Unknown critical field injected (wall-clock `expires_at_ms`, kills M6).
    let Value::Map(mut grant_entries) = token.grant.to_cbor_value() else {
        panic!("expected map");
    };
    grant_entries.push((
        Value::Text("expires_at_ms".to_owned()),
        Value::UInt(1_700_000_000_000),
    ));
    let injected_bytes = encode_canonical(&Value::Map(grant_entries)).unwrap();
    assert_eq!(
        LeaseGrant::decode_canonical(&injected_bytes),
        Err(LeaseError::UnknownField {
            field: "expires_at_ms".to_owned()
        })
    );

    // Explicit `null` for optional field (`renewer_delegate_pk: null`) rejected.
    let Value::Map(mut null_entries) = token.grant.to_cbor_value() else {
        panic!("expected map");
    };
    null_entries.push((Value::Text("renewer_delegate_pk".to_owned()), Value::Null));
    let null_bytes = encode_canonical(&Value::Map(null_entries)).unwrap();
    assert!(matches!(
        LeaseGrant::decode_canonical(&null_bytes),
        Err(LeaseError::InvalidField {
            field: "renewer_delegate_pk",
            ..
        })
    ));

    // Unsupported version v = 2 rejected.
    let Value::Map(mut v2_entries) = token.grant.to_cbor_value() else {
        panic!("expected map");
    };
    for (k, v) in &mut v2_entries {
        if *k == Value::Text("v".to_owned()) {
            *v = Value::UInt(2);
        }
    }
    let v2_bytes = encode_canonical(&Value::Map(v2_entries)).unwrap();
    assert_eq!(
        LeaseGrant::decode_canonical(&v2_bytes),
        Err(LeaseError::UnsupportedVersion { found: 2 })
    );

    // Every single-byte flip across the entire serialized token fails decode_and_verify.
    for idx in 0..token_bytes.len() {
        let mut flipped = token_bytes.clone();
        flipped[idx] ^= 0x01;
        assert!(
            LeaseToken::decode_and_verify(&flipped).is_err(),
            "byte flip at index {idx} was unexpectedly accepted"
        );
    }

    // Round-trip for LeaseCancelled and LeaseRenewalDelegate as well.
    let delegate =
        LeaseRenewalDelegate::sign_root(&token, relay_pk, 30_000, 90_000, &holder).unwrap();
    let del_bytes = delegate.to_canonical_cbor().unwrap();
    assert_eq!(
        LeaseRenewalDelegate::decode_and_verify(&del_bytes).unwrap(),
        delegate
    );

    let cancel = LeaseCancelled::sign(
        LeaseCancelledRecord {
            version: LEASE_WIRE_VERSION,
            lease_id: token.lease_id(),
            domain: token.domain(),
            resource_id: token.grant.resource_id,
            issuer_pk,
            holder_pk,
            cancelled_by_pk: holder_pk,
            final_epoch: 2,
            reason: None,
        },
        &holder,
    )
    .unwrap();
    let cancel_bytes = cancel.to_canonical_cbor().unwrap();
    assert_eq!(
        LeaseCancelled::decode_and_verify(&cancel_bytes).unwrap(),
        cancel
    );
}

// ---------------------------------------------------------------------------
// U8: Weak / torsion / mixed-order / non-canonical keys & forged signatures
// ---------------------------------------------------------------------------

#[test]
fn weak_torsion_non_canonical_keys_and_forged_signatures_rejected() {
    let issuer = key_from_seed(40);
    let holder = key_from_seed(41);
    let issuer_pk = issuer.verifying_key().to_bytes();
    let holder_pk = holder.verifying_key().to_bytes();

    // All 8 small-order torsion points rejected (kills M4).
    for (idx, torsion_pt) in EIGHT_TORSION.iter().enumerate() {
        let bytes = torsion_pt.compress().to_bytes();
        assert_eq!(
            verify_lease_public_key(&bytes, "test_key"),
            Err(LeaseError::WeakKey { field: "test_key" }),
            "EIGHT_TORSION[{idx}] must fail as WeakKey"
        );
        assert!(LeaseMap::new(bytes).is_err());
    }

    // Mixed-order point P + EIGHT_TORSION[4] (has torsion component -> !is_torsion_free).
    let valid_pt = CompressedEdwardsY(issuer_pk).decompress().unwrap();
    let mixed = (valid_pt + EIGHT_TORSION[4]).compress().to_bytes();
    assert_eq!(
        verify_lease_public_key(&mixed, "mixed_key"),
        Err(LeaseError::WeakKey { field: "mixed_key" })
    );

    // Non-canonical Edwards encoding rejected.
    let non_canon = non_canonical_edwards_point();
    assert!(verify_lease_public_key(&non_canon, "non_canon").is_err());

    // Identity forgery rejected by verify_ed25519_strict.
    let id_sig = identity_forgery();
    assert_eq!(
        verify_ed25519_strict(&IDENTITY_KEY, "issuer_pk", b"any message", &id_sig),
        Err(LeaseError::WeakKey { field: "issuer_pk" })
    );

    // Non-canonical s = s + L rejected.
    let mut fence = LeaseFence::new(0);
    let req = sample_request(holder_pk, 99, issuer_pk);
    let grant = negotiate_lease(
        &req,
        issuer_pk,
        &mut fence,
        LeaseNegotiationPolicy::simple(60_000),
    )
    .unwrap();
    let valid = LeaseToken::sign(grant, &issuer).unwrap();
    let mut malleated = valid.clone();
    malleated.signature = with_non_canonical_s(malleated.signature);
    assert_eq!(malleated.verify(), Err(LeaseError::InvalidSignature));

    // Small-order R rejected even with valid public key and canonical s < L:
    // 1. Starting from a valid signature (canonical s < L) with R replaced by identity.
    let mut small_r_naive = valid.clone();
    small_r_naive.signature[..32].copy_from_slice(&EIGHT_TORSION[0].compress().to_bytes());
    assert_eq!(small_r_naive.verify(), Err(LeaseError::InvalidSignature));

    // 2. Genuine signer-side r = 0 witness (R = EIGHT_TORSION[0] = identity,
    //    s = H(R || A || preimage) * a mod L, canonical s < L) that passes
    //    non-strict Verifier::verify (s * B == R + k * A), yet MUST be rejected
    //    by verify_ed25519_strict (kills M1b).
    let preimage = assemble_domain_bytes(
        LEASE_TOKEN_SIGNING_DOMAIN,
        &valid.grant.to_canonical_cbor().unwrap(),
    );
    let r_identity = EIGHT_TORSION[0].compress().to_bytes();
    let expanded: [u8; 64] = Sha512::digest(issuer.to_bytes()).into();
    let mut clamped = [0u8; 32];
    clamped.copy_from_slice(&expanded[..32]);
    clamped[0] &= 0xf8;
    clamped[31] &= 0x7f;
    clamped[31] |= 0x40;
    let secret_scalar = Scalar::from_bytes_mod_order(clamped);
    assert_eq!(
        (secret_scalar * ED25519_BASEPOINT_POINT)
            .compress()
            .to_bytes(),
        issuer_pk
    );
    let mut k_hasher = Sha512::new();
    k_hasher.update(r_identity);
    k_hasher.update(issuer_pk);
    k_hasher.update(&preimage);
    let k_wide: [u8; 64] = k_hasher.finalize().into();
    let k_scalar = Scalar::from_bytes_mod_order_wide(&k_wide);
    let s_scalar = k_scalar * secret_scalar;
    let mut small_r_sig = [0u8; 64];
    small_r_sig[..32].copy_from_slice(&r_identity);
    small_r_sig[32..].copy_from_slice(s_scalar.as_bytes());
    assert!(Option::<Scalar>::from(Scalar::from_canonical_bytes(s_scalar.to_bytes())).is_some());
    assert!(
        issuer
            .verifying_key()
            .verify(&preimage, &Signature::from_bytes(&small_r_sig))
            .is_ok()
    );
    let mut small_r = valid;
    small_r.signature = small_r_sig;
    assert_eq!(small_r.verify(), Err(LeaseError::InvalidSignature));
}

#[test]
fn verify_from_issuer_and_map_insert_verified_reject_rogue_issuer() {
    let expected_issuer = key_from_seed(42);
    let rogue_issuer = key_from_seed(43);
    let holder = key_from_seed(44);
    let expected_pk = expected_issuer.verifying_key().to_bytes();
    let rogue_pk = rogue_issuer.verifying_key().to_bytes();
    let holder_pk = holder.verifying_key().to_bytes();
    assert_ne!(expected_pk, rogue_pk);

    // Mint a validly self-signed LeaseToken under rogue_issuer != expected_issuer.
    let mut rogue_fence = LeaseFence::new(0);
    let rogue_req = sample_request(holder_pk, 101, rogue_pk);
    let rogue_grant = negotiate_lease(
        &rogue_req,
        rogue_pk,
        &mut rogue_fence,
        LeaseNegotiationPolicy::simple(60_000),
    )
    .unwrap();
    let rogue_token = LeaseToken::sign(rogue_grant, &rogue_issuer).unwrap();
    assert_eq!(rogue_token.verify(), Ok(()));
    assert_eq!(rogue_token.verify_from_issuer(&rogue_pk), Ok(()));

    // Issuer pinning MUST fail closed with IssuerMismatch (kills M1c).
    assert_eq!(
        rogue_token.verify_from_issuer(&expected_pk),
        Err(LeaseError::IssuerMismatch)
    );

    // LeaseMap::insert_verified MUST reject rogue_token and keep map unchanged.
    let mut map = LeaseMap::new(expected_pk).unwrap();
    assert!(map.is_empty());
    assert_eq!(
        map.insert_verified(
            rogue_token.clone(),
            LeaseNegotiationPolicy::simple(60_000),
            1,
            1_000,
        ),
        Err(LeaseError::IssuerMismatch)
    );
    assert!(map.is_empty());
    assert_eq!(map.get_token(rogue_token.lease_id()), None);

    // Control: an identically shaped token signed by expected_issuer is accepted.
    let mut expected_fence = LeaseFence::new(0);
    let good_req = sample_request(holder_pk, 102, expected_pk);
    let good_grant = negotiate_lease(
        &good_req,
        expected_pk,
        &mut expected_fence,
        LeaseNegotiationPolicy::simple(60_000),
    )
    .unwrap();
    let good_token = LeaseToken::sign(good_grant, &expected_issuer).unwrap();
    assert!(
        map.insert_verified(
            good_token.clone(),
            LeaseNegotiationPolicy::simple(60_000),
            1,
            1_000,
        )
        .is_ok()
    );
    assert_eq!(map.len(), 1);
    assert_eq!(map.get_token(good_token.lease_id()), Some(&good_token));
}

// ---------------------------------------------------------------------------
// U9: Cross-type domain separation & distinct deterministic digests
// ---------------------------------------------------------------------------

#[test]
fn cross_type_domain_separation_prevents_signature_confusion() {
    let key = key_from_seed(50);
    let pk = key.verifying_key().to_bytes();
    let payload = b"shared-canonical-body-bytes";

    let domains = [
        LEASE_TOKEN_SIGNING_DOMAIN,
        LEASE_CANCEL_SIGNING_DOMAIN,
        LEASE_DELEGATE_SIGNING_DOMAIN,
    ];
    for (i, d_sign) in domains.iter().enumerate() {
        let mut pre_sign = Vec::from(*d_sign);
        pre_sign.extend_from_slice(payload);
        let sig = key.sign(&pre_sign).to_bytes();

        for (j, d_verify) in domains.iter().enumerate() {
            let mut pre_verify = Vec::from(*d_verify);
            pre_verify.extend_from_slice(payload);
            let res = verify_ed25519_strict(&pk, "pk", &pre_verify, &sig);
            if i == j {
                assert_eq!(res, Ok(()));
            } else {
                assert_eq!(
                    res,
                    Err(LeaseError::InvalidSignature),
                    "cross-domain signature from domain {i} accepted under domain {j}"
                );
            }
        }
    }

    // Also verify all 3 digest domains are mutually distinct.
    assert_ne!(LEASE_TOKEN_DIGEST_DOMAIN, LEASE_CANCEL_DIGEST_DOMAIN);
    assert_ne!(LEASE_TOKEN_DIGEST_DOMAIN, LEASE_DELEGATE_DIGEST_DOMAIN);
    assert_ne!(LEASE_CANCEL_DIGEST_DOMAIN, LEASE_DELEGATE_DIGEST_DOMAIN);
    assert_ne!(LEASE_TOKEN_SIGNING_DOMAIN, LEASE_CANCEL_SIGNING_DOMAIN);
    assert_ne!(LEASE_TOKEN_SIGNING_DOMAIN, LEASE_DELEGATE_SIGNING_DOMAIN);
    assert_ne!(LEASE_CANCEL_SIGNING_DOMAIN, LEASE_DELEGATE_SIGNING_DOMAIN);

    // Real records have deterministic, mutually distinct digests.
    let holder = key_from_seed(51);
    let relay = key_from_seed(52);
    let holder_pk = holder.verifying_key().to_bytes();
    let relay_pk = relay.verifying_key().to_bytes();
    let mut fence = LeaseFence::new(0);
    let grant = negotiate_lease(
        &sample_request(holder_pk, 1, pk),
        pk,
        &mut fence,
        LeaseNegotiationPolicy::simple(60_000),
    )
    .unwrap();
    let token = LeaseToken::sign(grant, &key).unwrap();
    let delegate =
        LeaseRenewalDelegate::sign_root(&token, relay_pk, 30_000, 60_000, &holder).unwrap();
    let cancel = LeaseCancelled::sign(
        LeaseCancelledRecord {
            version: LEASE_WIRE_VERSION,
            lease_id: token.lease_id(),
            domain: token.domain(),
            resource_id: token.grant.resource_id.clone(),
            issuer_pk: pk,
            holder_pk,
            cancelled_by_pk: pk,
            final_epoch: 2,
            reason: None,
        },
        &key,
    )
    .unwrap();

    let td = token.token_digest().unwrap();
    let dd = delegate.delegate_digest().unwrap();
    let cd = cancel.cancel_digest().unwrap();
    assert_eq!(td, token.token_digest().unwrap());
    assert_ne!(td, dd);
    assert_ne!(td, cd);
    assert_ne!(dd, cd);

    // Independent verification of actual signing preimages (kills M5b, M5c, and token-domain swaps).
    let grant_cbor = token.grant.to_canonical_cbor().unwrap();
    let token_sig_input = assemble_domain_bytes(LEASE_TOKEN_SIGNING_DOMAIN, &grant_cbor);
    assert_eq!(
        verify_ed25519_strict(&pk, "issuer_pk", &token_sig_input, &token.signature),
        Ok(())
    );

    let cancel_body_cbor = cancel.record.to_canonical_cbor().unwrap();
    let cancel_sig_input = assemble_domain_bytes(LEASE_CANCEL_SIGNING_DOMAIN, &cancel_body_cbor);
    assert_eq!(
        verify_ed25519_strict(&pk, "cancelled_by_pk", &cancel_sig_input, &cancel.signature),
        Ok(())
    );

    let delegate_body_cbor = delegate.spec.to_canonical_cbor().unwrap();
    let delegate_sig_input =
        assemble_domain_bytes(LEASE_DELEGATE_SIGNING_DOMAIN, &delegate_body_cbor);
    assert_eq!(
        verify_ed25519_strict(
            &holder_pk,
            "grantor_pk",
            &delegate_sig_input,
            &delegate.signature,
        ),
        Ok(())
    );

    // Independent BLAKE3(LEASE_*_DIGEST_DOMAIN || obj.to_canonical_cbor()) checks (kills B7).
    assert_eq!(
        td,
        expected_domain_blake3(
            LEASE_TOKEN_DIGEST_DOMAIN,
            &token.to_canonical_cbor().unwrap(),
        )
    );
    assert_eq!(
        cd,
        expected_domain_blake3(
            LEASE_CANCEL_DIGEST_DOMAIN,
            &cancel.to_canonical_cbor().unwrap(),
        )
    );
    assert_eq!(
        dd,
        expected_domain_blake3(
            LEASE_DELEGATE_DIGEST_DOMAIN,
            &delegate.to_canonical_cbor().unwrap(),
        )
    );

    // Cross-domain forgeries MUST be rejected by verify() (kills M5b & M5c verify call sites).
    let wrong_token_preimage = assemble_domain_bytes(LEASE_CANCEL_SIGNING_DOMAIN, &grant_cbor);
    let forged_token = LeaseToken {
        grant: token.grant,
        signature: key.sign(&wrong_token_preimage).to_bytes(),
    };
    assert_eq!(forged_token.verify(), Err(LeaseError::InvalidSignature));

    let wrong_cancel_preimage =
        assemble_domain_bytes(LEASE_TOKEN_SIGNING_DOMAIN, &cancel_body_cbor);
    let forged_cancel = LeaseCancelled {
        record: cancel.record,
        signature: key.sign(&wrong_cancel_preimage).to_bytes(),
    };
    assert_eq!(forged_cancel.verify(), Err(LeaseError::InvalidSignature));

    let wrong_delegate_preimage =
        assemble_domain_bytes(LEASE_TOKEN_SIGNING_DOMAIN, &delegate_body_cbor);
    let forged_delegate = LeaseRenewalDelegate {
        spec: delegate.spec,
        signature: holder.sign(&wrong_delegate_preimage).to_bytes(),
    };
    assert_eq!(forged_delegate.verify(), Err(LeaseError::InvalidSignature));
}

// ---------------------------------------------------------------------------
// U10: LeaseMap renew_batch clamping, duplicates, isolation & epoch bumps
// ---------------------------------------------------------------------------

#[test]
fn lease_map_renew_batch_clamping_duplicates_and_epoch_bump() {
    let issuer = key_from_seed(60);
    let holder_a = key_from_seed(61);
    let holder_b = key_from_seed(62);
    let outsider = key_from_seed(63);
    let issuer_pk = issuer.verifying_key().to_bytes();
    let holder_a_pk = holder_a.verifying_key().to_bytes();
    let second_holder_pk = holder_b.verifying_key().to_bytes();
    let outsider_pk = outsider.verifying_key().to_bytes();

    let mut map = LeaseMap::new(issuer_pk).unwrap();
    assert!(map.is_empty());

    let req_a = sample_request(holder_a_pk, 1, issuer_pk);
    let mut req_b = sample_request(second_holder_pk, 2, issuer_pk);
    req_b.renewable = false;
    let req_c = sample_request(holder_a_pk, 3, issuer_pk);

    let policy_a = LeaseNegotiationPolicy {
        max_ttl_ms: 60_000,
        max_renew_ttl_ms: 30_000,
        allow_renewal: true,
        allow_delegated_renewal: true,
        rtt_safety_margin_ms: 0,
    };
    let (tok_a, _) = map.issue(&req_a, policy_a, 2, 1_000, &issuer).unwrap();
    let (tok_b, _) = map.issue(&req_b, policy_a, 2, 1_000, &issuer).unwrap();
    let (tok_c, _) = map
        .issue(
            &req_c,
            LeaseNegotiationPolicy::simple(5_000),
            2,
            1_000,
            &issuer,
        )
        .unwrap();
    assert_eq!(map.len(), 3);

    // Oversized batch rejected upfront.
    let huge = RenewBatchRequest {
        entries: (0..=MAX_RENEW_BATCH_SIZE)
            .map(|_| RenewEntryRequest {
                lease_id: tok_a.lease_id(),
                requested_ttl_ms: 10_000,
                authority: RenewalAuthority::Direct {
                    requester_pk: holder_a_pk,
                },
            })
            .collect(),
    };
    assert_eq!(
        map.renew_batch(&huge, 2_000, &issuer),
        Err(LeaseError::RenewBatchTooLarge {
            len: MAX_RENEW_BATCH_SIZE + 1,
            max: MAX_RENEW_BATCH_SIZE,
        })
    );

    // Mixed batch at t = 6_000:
    // - tok_a: valid renewal (clamped to 30_000, epoch 1 -> 2)
    // - tok_a (duplicate!): rejected with DuplicateLeaseInBatch without double-bump (kills M7)
    // - tok_b: non-renewable -> rejected
    // - tok_c: expired at 6_000 (1_000 + 5_000) -> rejected
    // - unknown lease -> LeaseNotFound
    let unknown_id = LeaseId([0xaa; 16]);
    let batch = RenewBatchRequest {
        entries: vec![
            RenewEntryRequest {
                lease_id: tok_a.lease_id(),
                requested_ttl_ms: 999_999,
                authority: RenewalAuthority::Direct {
                    requester_pk: holder_a_pk,
                },
            },
            RenewEntryRequest {
                lease_id: tok_a.lease_id(),
                requested_ttl_ms: 10_000,
                authority: RenewalAuthority::Direct {
                    requester_pk: holder_a_pk,
                },
            },
            RenewEntryRequest {
                lease_id: tok_b.lease_id(),
                requested_ttl_ms: 10_000,
                authority: RenewalAuthority::Direct {
                    requester_pk: second_holder_pk,
                },
            },
            RenewEntryRequest {
                lease_id: tok_c.lease_id(),
                requested_ttl_ms: 5_000,
                authority: RenewalAuthority::Direct {
                    requester_pk: holder_a_pk,
                },
            },
            RenewEntryRequest {
                lease_id: unknown_id,
                requested_ttl_ms: 5_000,
                authority: RenewalAuthority::Direct {
                    requester_pk: holder_a_pk,
                },
            },
        ],
    };

    let resp = map.renew_batch(&batch, 6_000, &issuer).unwrap();
    assert_eq!(resp.outcomes.len(), 5);

    match &resp.outcomes[0] {
        RenewOutcome::Renewed {
            lease_id,
            token,
            window,
        } => {
            assert_eq!(*lease_id, tok_a.lease_id());
            assert_eq!(token.epoch(), 2);
            assert_eq!(token.granted_ttl_ms(), 30_000);
            assert_eq!(token.domain(), tok_a.domain());
            assert_eq!(token.grant.resource_id, tok_a.grant.resource_id);
            assert_eq!(token.grant.scope_id, tok_a.grant.scope_id);
            assert_eq!(token.scope_digest(), tok_a.scope_digest());
            assert_eq!(token.holder_pk(), tok_a.holder_pk());
            assert_eq!(token.issuer_pk(), tok_a.issuer_pk());
            assert_eq!(window.granted_at_mono_ms(), 6_000);
            assert_eq!(window.deadline_mono_ms(), 36_000);
            assert!(token.verify().is_ok());
        }
        other @ RenewOutcome::Rejected { .. } => panic!("expected Renewed, got {other:?}"),
    }
    assert_eq!(
        resp.outcomes[1],
        RenewOutcome::Rejected {
            lease_id: tok_a.lease_id(),
            error: LeaseError::DuplicateLeaseInBatch {
                lease_id: tok_a.lease_id(),
            },
        }
    );
    assert_eq!(
        map.active_fence(tok_a.lease_id()).unwrap().active_epoch(),
        2
    );
    assert_eq!(
        resp.outcomes[2],
        RenewOutcome::Rejected {
            lease_id: tok_b.lease_id(),
            error: LeaseError::LeaseNotRenewable {
                lease_id: tok_b.lease_id(),
            },
        }
    );
    assert!(matches!(
        resp.outcomes[3],
        RenewOutcome::Rejected {
            error: LeaseError::LeaseExpired { .. },
            ..
        }
    ));
    assert_eq!(
        resp.outcomes[4],
        RenewOutcome::Rejected {
            lease_id: unknown_id,
            error: LeaseError::LeaseNotFound {
                lease_id: unknown_id,
            },
        }
    );

    // Unauthorized requester & clock regression rejected per-entry.
    let unauth_batch = RenewBatchRequest {
        entries: vec![RenewEntryRequest {
            lease_id: tok_a.lease_id(),
            requested_ttl_ms: 10_000,
            authority: RenewalAuthority::Direct {
                requester_pk: outsider_pk,
            },
        }],
    };
    let unauth_resp = map.renew_batch(&unauth_batch, 7_000, &issuer).unwrap();
    assert_eq!(
        unauth_resp.outcomes[0],
        RenewOutcome::Rejected {
            lease_id: tok_a.lease_id(),
            error: LeaseError::UnauthorizedRenewal {
                lease_id: tok_a.lease_id(),
            },
        }
    );

    let regressed_batch = RenewBatchRequest {
        entries: vec![RenewEntryRequest {
            lease_id: tok_a.lease_id(),
            requested_ttl_ms: 10_000,
            authority: RenewalAuthority::Direct {
                requester_pk: holder_a_pk,
            },
        }],
    };
    let regressed_resp = map.renew_batch(&regressed_batch, 5_999, &issuer).unwrap();
    assert_eq!(
        regressed_resp.outcomes[0],
        RenewOutcome::Rejected {
            lease_id: tok_a.lease_id(),
            error: LeaseError::MonotonicClockRegression {
                anchor_mono_ms: 6_000,
                now_mono_ms: 5_999,
            },
        }
    );

    // Fence at u64::MAX fails renewal closed without corrupting state (kills M3).
    let max_req = sample_request(holder_a_pk, 99, issuer_pk);
    let max_grant = negotiate_lease_at_epoch(
        &max_req,
        issuer_pk,
        u64::MAX,
        LeaseNegotiationPolicy::simple(60_000),
    )
    .unwrap();
    let max_tok = LeaseToken::sign(max_grant, &issuer).unwrap();
    map.insert_verified(
        max_tok.clone(),
        LeaseNegotiationPolicy::simple(60_000),
        2,
        10_000,
    )
    .unwrap();
    let overflow_resp = map
        .renew_batch(
            &RenewBatchRequest {
                entries: vec![RenewEntryRequest {
                    lease_id: max_tok.lease_id(),
                    requested_ttl_ms: 10_000,
                    authority: RenewalAuthority::Direct {
                        requester_pk: holder_a_pk,
                    },
                }],
            },
            11_000,
            &issuer,
        )
        .unwrap();
    assert_eq!(
        overflow_resp.outcomes[0],
        RenewOutcome::Rejected {
            lease_id: max_tok.lease_id(),
            error: LeaseError::EpochOverflow {
                current_epoch: u64::MAX,
            },
        }
    );
    assert_eq!(
        map.active_fence(max_tok.lease_id()).unwrap().active_epoch(),
        u64::MAX
    );
}

// ---------------------------------------------------------------------------
// U11: LeaseMap cancel idempotency, audit record, fencing & u64::MAX safety
// ---------------------------------------------------------------------------

#[test]
fn lease_map_cancel_idempotency_audit_and_fencing() {
    let issuer = key_from_seed(70);
    let holder = key_from_seed(71);
    let relay = key_from_seed(72);
    let issuer_pk = issuer.verifying_key().to_bytes();
    let holder_pk = holder.verifying_key().to_bytes();
    let relay_pk = relay.verifying_key().to_bytes();

    let mut map = LeaseMap::new(issuer_pk).unwrap();
    let req = sample_request(holder_pk, 1, issuer_pk);
    let (tok, _) = map
        .issue(
            &req,
            LeaseNegotiationPolicy::simple(60_000),
            2,
            1_000,
            &issuer,
        )
        .unwrap();
    assert!(map.is_active(tok.lease_id(), 1_500));
    assert_eq!(map.check_access(tok.lease_id(), 1, 1_500), Ok(()));

    // Outsider / delegate cannot cancel.
    assert_eq!(
        map.cancel(tok.lease_id(), relay_pk, None, &issuer),
        Err(LeaseError::UnauthorizedCancel {
            lease_id: tok.lease_id(),
        })
    );

    // Holder cancels -> signed LeaseCancelled with final_epoch = 2.
    let c1 = map
        .cancel(
            tok.lease_id(),
            holder_pk,
            Some("user closed app".to_owned()),
            &issuer,
        )
        .unwrap();
    assert!(c1.verify_for_lease(&tok).is_ok());
    assert_eq!(c1.record.final_epoch, 2);
    assert_eq!(map.active_fence(tok.lease_id()).unwrap().active_epoch(), 2);
    assert!(!map.is_active(tok.lease_id(), 1_500));
    assert_eq!(
        map.check_access(tok.lease_id(), 1, 1_500),
        Err(LeaseError::LeaseAlreadyCancelled {
            lease_id: tok.lease_id(),
            final_epoch: 2,
        })
    );

    // Repeat cancel is 100% idempotent (identical record, epoch, signature, digest; kills M11).
    let c2 = map
        .cancel(
            tok.lease_id(),
            issuer_pk,
            Some("different reason ignored".to_owned()),
            &issuer,
        )
        .unwrap();
    let c3 = map
        .cancel(tok.lease_id(), holder_pk, None, &issuer)
        .unwrap();
    assert_eq!(c1, c2);
    assert_eq!(c1, c3);
    assert_eq!(c1.cancel_digest().unwrap(), c2.cancel_digest().unwrap());
    assert_eq!(map.active_fence(tok.lease_id()).unwrap().active_epoch(), 2);

    // Post-cancel renewal fails closed.
    let post_cancel = map
        .renew_batch(
            &RenewBatchRequest {
                entries: vec![RenewEntryRequest {
                    lease_id: tok.lease_id(),
                    requested_ttl_ms: 10_000,
                    authority: RenewalAuthority::Direct {
                        requester_pk: holder_pk,
                    },
                }],
            },
            2_000,
            &issuer,
        )
        .unwrap();
    assert_eq!(
        post_cancel.outcomes[0],
        RenewOutcome::Rejected {
            lease_id: tok.lease_id(),
            error: LeaseError::LeaseAlreadyCancelled {
                lease_id: tok.lease_id(),
                final_epoch: 2,
            },
        }
    );

    // Cancellation at u64::MAX still succeeds cleanly (never traps).
    let max_grant = negotiate_lease_at_epoch(
        &sample_request(holder_pk, 55, issuer_pk),
        issuer_pk,
        u64::MAX,
        LeaseNegotiationPolicy::simple(60_000),
    )
    .unwrap();
    let max_tok = LeaseToken::sign(max_grant, &issuer).unwrap();
    map.insert_verified(
        max_tok.clone(),
        LeaseNegotiationPolicy::simple(60_000),
        1,
        1_000,
    )
    .unwrap();
    let max_cancel = map
        .cancel(max_tok.lease_id(), issuer_pk, None, &issuer)
        .unwrap();
    assert_eq!(max_cancel.record.final_epoch, u64::MAX);
    assert!(max_cancel.verify_for_lease(&max_tok).is_ok());

    let repeated_max_cancel = map
        .cancel(
            max_tok.lease_id(),
            holder_pk,
            Some("repeat cancel at u64::MAX".to_owned()),
            &issuer,
        )
        .unwrap();
    assert_eq!(repeated_max_cancel, max_cancel);
    assert_eq!(
        map.active_fence(max_tok.lease_id()).unwrap().active_epoch(),
        u64::MAX
    );
    assert_eq!(
        map.check_access(max_tok.lease_id(), u64::MAX, 1_500),
        Err(LeaseError::LeaseAlreadyCancelled {
            lease_id: max_tok.lease_id(),
            final_epoch: u64::MAX,
        })
    );

    // cancel_all mixed valid + unknown and batch bound.
    let unknown = LeaseId([0xee; 16]);
    let batch_res = map
        .cancel_all(&[tok.lease_id(), unknown], issuer_pk, None, &issuer)
        .unwrap();
    assert_eq!(batch_res.len(), 2);
    assert_eq!(batch_res[0].1.as_ref().unwrap(), &c1);
    assert_eq!(
        batch_res[1].1,
        Err(LeaseError::LeaseNotFound { lease_id: unknown })
    );

    let too_many = vec![tok.lease_id(); MAX_RENEW_BATCH_SIZE + 1];
    assert_eq!(
        map.cancel_all(&too_many, issuer_pk, None, &issuer),
        Err(LeaseError::RenewBatchTooLarge {
            len: MAX_RENEW_BATCH_SIZE + 1,
            max: MAX_RENEW_BATCH_SIZE,
        })
    );
}

// ---------------------------------------------------------------------------
// U12: LeaseRenewalDelegate chain attenuation, privilege separation & anti-reanchor
// ---------------------------------------------------------------------------

#[test]
fn lease_renewal_delegate_chain_attenuation_and_expiry() {
    let issuer = key_from_seed(80);
    let holder = key_from_seed(81);
    let relay1 = key_from_seed(82);
    let relay2 = key_from_seed(83);
    let relay3 = key_from_seed(84);
    let issuer_pk = issuer.verifying_key().to_bytes();
    let holder_pk = holder.verifying_key().to_bytes();
    let relay1_pk = relay1.verifying_key().to_bytes();
    let relay2_pk = relay2.verifying_key().to_bytes();
    let relay3_pk = relay3.verifying_key().to_bytes();

    let mut map = LeaseMap::new(issuer_pk).unwrap();
    let mut req = sample_request(holder_pk, 1, issuer_pk);
    req.renewer_delegate_pk = Some(relay1_pk);
    let policy = LeaseNegotiationPolicy {
        max_ttl_ms: 60_000,
        max_renew_ttl_ms: 40_000,
        allow_renewal: true,
        allow_delegated_renewal: true,
        rtt_safety_margin_ms: 0,
    };
    let (tok, _) = map.issue(&req, policy, 2, 1_000, &issuer).unwrap();

    // Pinned delegate mismatch rejected.
    assert!(matches!(
        LeaseRenewalDelegate::sign_root(&tok, relay2_pk, 20_000, 30_000, &holder),
        Err(LeaseError::DelegateMismatch { .. })
    ));

    // Widening max_renew_ttl_ms beyond token rejected.
    assert_eq!(
        LeaseRenewalDelegate::sign_root(&tok, relay1_pk, 40_001, 30_000, &holder),
        Err(LeaseError::DelegateWidening {
            field: "max_renew_ttl_ms",
            child_ms: 40_001,
            parent_ms: 40_000,
        })
    );

    // Valid depth-1 root delegate + depth-2 attenuated child delegate.
    let d1 = LeaseRenewalDelegate::sign_root(&tok, relay1_pk, 25_000, 10_000, &holder).unwrap();
    assert!(!d1.capabilities_exercisable());

    // Widening child rejected.
    assert_eq!(
        d1.attenuate(relay2_pk, 25_001, 10_000, 2, &relay1),
        Err(LeaseError::DelegateWidening {
            field: "max_renew_ttl_ms",
            child_ms: 25_001,
            parent_ms: 25_000,
        })
    );
    assert_eq!(
        d1.attenuate(relay2_pk, 15_000, 10_001, 2, &relay1),
        Err(LeaseError::DelegateWidening {
            field: "delegate_ttl_ms",
            child_ms: 10_001,
            parent_ms: 10_000,
        })
    );

    let d2 = d1.attenuate(relay2_pk, 12_000, 8_000, 2, &relay1).unwrap();
    // Depth 3 exceeds policy max_depth = 2.
    assert_eq!(
        d2.attenuate(relay3_pk, 10_000, 5_000, 2, &relay2),
        Err(LeaseError::DelegationDepthExceeded {
            depth: 3,
            max_depth: 2,
        })
    );

    // Delegated renewal at t = 2_000 clamps TTL strictly to leaf's 12_000 (kills M9)
    // and anchors d1 (deadline 12_000) & d2 (deadline 10_000) ONCE!
    let chain = vec![d1, d2.clone()];
    let r1 = map
        .renew_batch(
            &RenewBatchRequest {
                entries: vec![RenewEntryRequest {
                    lease_id: tok.lease_id(),
                    requested_ttl_ms: 60_000,
                    authority: RenewalAuthority::Delegated {
                        requester_pk: relay2_pk,
                        chain: chain.clone(),
                    },
                }],
            },
            2_000,
            &issuer,
        )
        .unwrap();
    match &r1.outcomes[0] {
        RenewOutcome::Renewed { token, .. } => {
            assert_eq!(token.granted_ttl_ms(), 12_000);
            assert_eq!(token.epoch(), 2);
        }
        other @ RenewOutcome::Rejected { .. } => {
            panic!("expected delegated Renewed, got {other:?}")
        }
    }

    // Second renewal at t = 9_999 still succeeds (d2 expires at 2_000 + 8_000 = 10_000).
    let r2 = map
        .renew_batch(
            &RenewBatchRequest {
                entries: vec![RenewEntryRequest {
                    lease_id: tok.lease_id(),
                    requested_ttl_ms: 12_000,
                    authority: RenewalAuthority::Delegated {
                        requester_pk: relay2_pk,
                        chain: chain.clone(),
                    },
                }],
            },
            9_999,
            &issuer,
        )
        .unwrap();
    assert!(matches!(r2.outcomes[0], RenewOutcome::Renewed { .. }));

    // Anti-reanchor proof (kills M8!): at t = 10_000, d2's original anchor (2_000 + 8_000)
    // has expired EVEN THOUGH d2 was presented inline at t = 9_999!
    let r3 = map
        .renew_batch(
            &RenewBatchRequest {
                entries: vec![RenewEntryRequest {
                    lease_id: tok.lease_id(),
                    requested_ttl_ms: 12_000,
                    authority: RenewalAuthority::Delegated {
                        requester_pk: relay2_pk,
                        chain,
                    },
                }],
            },
            10_000,
            &issuer,
        )
        .unwrap();
    assert_eq!(
        r3.outcomes[0],
        RenewOutcome::Rejected {
            lease_id: tok.lease_id(),
            error: LeaseError::DelegateExpired {
                deadline_mono_ms: 10_000,
                now_mono_ms: 10_000,
            },
        }
    );

    // Crafted CBOR with capabilities_exercisable: true MUST fail decode (kills M10).
    let Value::Map(mut tampered_spec) = d2.spec.to_cbor_value() else {
        panic!("expected map");
    };
    for (k, v) in &mut tampered_spec {
        if *k == Value::Text("capabilities_exercisable".to_owned()) {
            *v = Value::Bool(true);
        }
    }
    let crafted = encode_canonical(&Value::Map(vec![
        (Value::Text("spec".to_owned()), Value::Map(tampered_spec)),
        (
            Value::Text("signature".to_owned()),
            Value::Bytes(d2.signature.to_vec()),
        ),
    ]))
    .unwrap();
    assert_eq!(
        LeaseRenewalDelegate::decode_canonical(&crafted),
        Err(LeaseError::DelegateCannotExerciseCapabilities)
    );

    // TooManyDelegates cap (MAX_DELEGATES_PER_LEASE = 16).
    let mut map2 = LeaseMap::new(issuer_pk).unwrap();
    let req2 = sample_request(holder_pk, 77, issuer_pk);
    let (tok2, _) = map2.issue(&req2, policy, 1, 1_000, &issuer).unwrap();
    for idx in 0..MAX_DELEGATES_PER_LEASE {
        let seed = u8::try_from(100 + idx).unwrap();
        let dk = key_from_seed(seed).verifying_key().to_bytes();
        let d = LeaseRenewalDelegate::sign_root(&tok2, dk, 10_000, 60_000, &holder).unwrap();
        assert!(map2.register_delegate(&[d], 1_000).is_ok());
    }
    let overflow_dk = key_from_seed(250).verifying_key().to_bytes();
    let overflow_d =
        LeaseRenewalDelegate::sign_root(&tok2, overflow_dk, 10_000, 60_000, &holder).unwrap();
    assert_eq!(
        map2.register_delegate(&[overflow_d], 1_000),
        Err(LeaseError::TooManyDelegates {
            max: MAX_DELEGATES_PER_LEASE,
        })
    );
}

// ---------------------------------------------------------------------------
// U13: LeaseMap mark_expired, status, get_token & backward-clock no-resurrection
// ---------------------------------------------------------------------------

#[test]
fn lease_map_mark_expired_status_get_token_and_backward_clock_no_resurrection() {
    let issuer = key_from_seed(85);
    let holder = key_from_seed(86);
    let relay = key_from_seed(87);
    let issuer_pk = issuer.verifying_key().to_bytes();
    let holder_pk = holder.verifying_key().to_bytes();
    let relay_pk = relay.verifying_key().to_bytes();

    let mut map = LeaseMap::new(issuer_pk).unwrap();
    let short_req = sample_request(holder_pk, 1, issuer_pk);
    let long_req = sample_request(holder_pk, 2, issuer_pk);

    let (short_tok, _) = map
        .issue(
            &short_req,
            LeaseNegotiationPolicy::simple(5_000),
            2,
            1_000,
            &issuer,
        )
        .unwrap();
    let (long_tok, _) = map
        .issue(
            &long_req,
            LeaseNegotiationPolicy::simple(60_000),
            2,
            1_000,
            &issuer,
        )
        .unwrap();

    // get_token & status lookup for known vs unknown leases.
    let unknown_id = LeaseId([0xdd; 16]);
    assert_eq!(map.get_token(short_tok.lease_id()), Some(&short_tok));
    assert_eq!(map.get_token(long_tok.lease_id()), Some(&long_tok));
    assert_eq!(map.get_token(unknown_id), None);
    assert_eq!(map.status(unknown_id, 2_000), None);

    let active_snap = map.status(short_tok.lease_id(), 2_000).unwrap();
    assert_eq!(
        active_snap,
        LeaseStateSnapshot {
            lease_id: short_tok.lease_id(),
            domain: LeaseDomain::Capability,
            state: LeaseLifecycleState::Active,
            active_epoch: 1,
            remaining_ms: 4_000,
        }
    );

    // Pre-anchor clock on an Active entry: status is advisory (clamped remaining_ms),
    // while is_active returns false and check_access rejects regression fail-closed.
    let pre_anchor_snap = map.status(short_tok.lease_id(), 500).unwrap();
    assert_eq!(pre_anchor_snap.state, LeaseLifecycleState::Active);
    assert_eq!(pre_anchor_snap.remaining_ms, 5_000);
    assert!(!map.is_active(short_tok.lease_id(), 500));
    assert_eq!(
        map.check_access(short_tok.lease_id(), 1, 500),
        Err(LeaseError::MonotonicClockRegression {
            anchor_mono_ms: 1_000,
            now_mono_ms: 500,
        })
    );

    // Populate delegate cache before sweeping short_tok.
    let root_del =
        LeaseRenewalDelegate::sign_root(&short_tok, relay_pk, 5_000, 30_000, &holder).unwrap();
    assert!(map.register_delegate(&[root_del], 2_000).is_ok());

    // Before deadline: mark_expired sweeps nothing.
    assert_eq!(map.mark_expired(5_999), Vec::<LeaseId>::new());

    // At exact deadline (1_000 + 5_000 = 6_000): short_tok expires, long_tok stays Active (kills B6).
    let swept_ids = map.mark_expired(6_000);
    assert_eq!(swept_ids, vec![short_tok.lease_id()]);
    // Repeat sweep at same timestamp is idempotent.
    assert_eq!(map.mark_expired(6_000), Vec::<LeaseId>::new());
    // Fence epoch is preserved after expiry sweep.
    assert_eq!(
        map.active_fence(short_tok.lease_id())
            .unwrap()
            .active_epoch(),
        1
    );

    // Backward clock (2_000 < 6_000) after mark_expired MUST NOT resurrect short_tok (kills B6).
    let expired_snap = map.status(short_tok.lease_id(), 2_000).unwrap();
    assert_eq!(
        expired_snap,
        LeaseStateSnapshot {
            lease_id: short_tok.lease_id(),
            domain: LeaseDomain::Capability,
            state: LeaseLifecycleState::Expired { final_epoch: 1 },
            active_epoch: 1,
            remaining_ms: 0,
        }
    );
    assert!(!map.is_active(short_tok.lease_id(), 2_000));
    assert_eq!(
        map.check_access(short_tok.lease_id(), 1, 2_000),
        Err(LeaseError::LeaseExpired {
            lease_id: short_tok.lease_id(),
            deadline_mono_ms: 6_000,
            now_mono_ms: 2_000,
        })
    );
    let renew_resp = map
        .renew_batch(
            &RenewBatchRequest {
                entries: vec![RenewEntryRequest {
                    lease_id: short_tok.lease_id(),
                    requested_ttl_ms: 5_000,
                    authority: RenewalAuthority::Direct {
                        requester_pk: holder_pk,
                    },
                }],
            },
            2_000,
            &issuer,
        )
        .unwrap();
    assert_eq!(
        renew_resp.outcomes[0],
        RenewOutcome::Rejected {
            lease_id: short_tok.lease_id(),
            error: LeaseError::LeaseExpired {
                lease_id: short_tok.lease_id(),
                deadline_mono_ms: 6_000,
                now_mono_ms: 2_000,
            },
        }
    );

    // Unexpired long_tok stays Active until explicitly cancelled, and later mark_expired leaves Cancelled intact.
    assert_eq!(
        map.status(long_tok.lease_id(), 6_000).unwrap().state,
        LeaseLifecycleState::Active
    );
    assert_eq!(
        map.status(long_tok.lease_id(), 6_000).unwrap().remaining_ms,
        55_000
    );
    let cancelled_rec = map
        .cancel(long_tok.lease_id(), holder_pk, None, &issuer)
        .unwrap();
    assert_eq!(cancelled_rec.record.final_epoch, 2);
    let cancelled_snap = map.status(long_tok.lease_id(), 6_000).unwrap();
    assert_eq!(
        cancelled_snap,
        LeaseStateSnapshot {
            lease_id: long_tok.lease_id(),
            domain: LeaseDomain::Capability,
            state: LeaseLifecycleState::Cancelled { final_epoch: 2 },
            active_epoch: 2,
            remaining_ms: 0,
        }
    );
    assert_eq!(map.mark_expired(100_000), Vec::<LeaseId>::new());
    assert_eq!(
        map.status(long_tok.lease_id(), 100_000).unwrap().state,
        LeaseLifecycleState::Cancelled { final_epoch: 2 }
    );
}

// ---------------------------------------------------------------------------
// U14: Multi-hop parent expiry blocks active child & fresh child registration
// ---------------------------------------------------------------------------

#[test]
fn lease_map_multihop_parent_expiry_blocks_active_child_and_new_registration() {
    let issuer = key_from_seed(90);
    let holder = key_from_seed(91);
    let parent_relay = key_from_seed(92);
    let child_relay = key_from_seed(93);
    let alt_relay = key_from_seed(94);
    let issuer_pk = issuer.verifying_key().to_bytes();
    let holder_pk = holder.verifying_key().to_bytes();
    let parent_relay_pk = parent_relay.verifying_key().to_bytes();
    let child_relay_pk = child_relay.verifying_key().to_bytes();
    let alt_relay_pk = alt_relay.verifying_key().to_bytes();

    let mut map = LeaseMap::new(issuer_pk).unwrap();
    let mut req = sample_request(holder_pk, 1, issuer_pk);
    req.renewer_delegate_pk = Some(parent_relay_pk);
    let policy = LeaseNegotiationPolicy {
        max_ttl_ms: 60_000,
        max_renew_ttl_ms: 40_000,
        allow_renewal: true,
        allow_delegated_renewal: true,
        rtt_safety_margin_ms: 0,
    };
    let (tok, _) = map.issue(&req, policy, 2, 1_000, &issuer).unwrap();

    // Anchor parent delegate d1 at t = 1_000 with delegate_ttl_ms = 10_000 -> deadline 11_000.
    let parent_del =
        LeaseRenewalDelegate::sign_root(&tok, parent_relay_pk, 25_000, 10_000, &holder).unwrap();
    let registered_digest = map
        .register_delegate(std::slice::from_ref(&parent_del), 1_000)
        .unwrap();
    assert_eq!(registered_digest, parent_del.delegate_digest().unwrap());

    // Attenuate child delegate d2 with delegate_ttl_ms = 10_000 and present [d1, d2] at t = 9_000.
    // d2 is first anchored at t = 9_000 (deadline 19_000), and the lease renews to [9_000, 21_000) at epoch 2.
    let child_del = parent_del
        .attenuate(child_relay_pk, 12_000, 10_000, 2, &parent_relay)
        .unwrap();
    let initial_resp = map
        .renew_batch(
            &RenewBatchRequest {
                entries: vec![RenewEntryRequest {
                    lease_id: tok.lease_id(),
                    requested_ttl_ms: 12_000,
                    authority: RenewalAuthority::Delegated {
                        requester_pk: child_relay_pk,
                        chain: vec![parent_del.clone(), child_del.clone()],
                    },
                }],
            },
            9_000,
            &issuer,
        )
        .unwrap();
    assert!(matches!(
        initial_resp.outcomes[0],
        RenewOutcome::Renewed { .. }
    ));
    assert_eq!(map.get_token(tok.lease_id()).unwrap().epoch(), 2);

    // At t = 11_000: lease is active ([9_000, 21_000)) and child d2 is within its own window ([9_000, 19_000)),
    // but parent d1 expired at 11_000 -> renewing [d1, d2] MUST fail with DelegateExpired(11_000).
    let blocked_resp = map
        .renew_batch(
            &RenewBatchRequest {
                entries: vec![RenewEntryRequest {
                    lease_id: tok.lease_id(),
                    requested_ttl_ms: 12_000,
                    authority: RenewalAuthority::Delegated {
                        requester_pk: child_relay_pk,
                        chain: vec![parent_del.clone(), child_del],
                    },
                }],
            },
            11_000,
            &issuer,
        )
        .unwrap();
    assert_eq!(
        blocked_resp.outcomes[0],
        RenewOutcome::Rejected {
            lease_id: tok.lease_id(),
            error: LeaseError::DelegateExpired {
                deadline_mono_ms: 11_000,
                now_mono_ms: 11_000,
            },
        }
    );
    assert_eq!(map.active_fence(tok.lease_id()).unwrap().active_epoch(), 2);

    // Registering a brand-new child d2_alt under expired parent d1 MUST also fail with DelegateExpired(11_000).
    let alt_child_del = parent_del
        .attenuate(alt_relay_pk, 10_000, 10_000, 2, &parent_relay)
        .unwrap();
    assert_eq!(
        map.register_delegate(&[parent_del, alt_child_del], 11_000),
        Err(LeaseError::DelegateExpired {
            deadline_mono_ms: 11_000,
            now_mono_ms: 11_000,
        })
    );
}

// ---------------------------------------------------------------------------
// U15: LeaseCancelled::verify_for_lease field linkage & stale epoch checks
// ---------------------------------------------------------------------------

#[test]
fn lease_cancelled_verify_for_lease_rejects_mismatched_fields_and_stale_epoch() {
    let issuer = key_from_seed(110);
    let holder = key_from_seed(111);
    let other_issuer = key_from_seed(112);
    let other_holder = key_from_seed(113);
    let issuer_pk = issuer.verifying_key().to_bytes();
    let holder_pk = holder.verifying_key().to_bytes();
    let other_issuer_pk = other_issuer.verifying_key().to_bytes();
    let other_holder_pk = other_holder.verifying_key().to_bytes();

    let req = sample_request(holder_pk, 42, issuer_pk);
    let grant =
        negotiate_lease_at_epoch(&req, issuer_pk, 5, LeaseNegotiationPolicy::simple(60_000))
            .unwrap();
    let token = LeaseToken::sign(grant, &issuer).unwrap();
    assert_eq!(token.verify(), Ok(()));
    assert_eq!(token.epoch(), 5);

    let base_record = LeaseCancelledRecord {
        version: LEASE_WIRE_VERSION,
        lease_id: token.lease_id(),
        domain: token.grant.domain,
        resource_id: token.grant.resource_id.clone(),
        issuer_pk,
        holder_pk,
        cancelled_by_pk: holder_pk,
        final_epoch: 5,
        reason: Some("explicit revocation".to_owned()),
    };

    // Positive control: matching identity fields at final_epoch == token.epoch() succeeds.
    let valid_cancel = LeaseCancelled::sign(base_record.clone(), &holder).unwrap();
    assert_eq!(valid_cancel.verify(), Ok(()));
    assert_eq!(valid_cancel.verify_for_lease(&token), Ok(()));

    // Negative 1 (kills M-NEW-1): validly signed cancellation with stale final_epoch < 5 fails.
    let mut stale_rec = base_record.clone();
    stale_rec.final_epoch = 2;
    let stale_cancel = LeaseCancelled::sign(stale_rec, &holder).unwrap();
    assert_eq!(stale_cancel.verify(), Ok(()));
    assert_eq!(
        stale_cancel.verify_for_lease(&token),
        Err(LeaseError::StaleEpoch {
            presented: 2,
            active: 5,
        })
    );

    // Negative 2: mismatched lease_id fails closed with CancelMismatch.
    let mut wrong_id_rec = base_record.clone();
    wrong_id_rec.lease_id =
        LeaseId::derive_deterministic(&issuer_pk, LeaseDomain::Capability, "world://alpha/cap", 99);
    assert_ne!(wrong_id_rec.lease_id, token.lease_id());
    let wrong_id = LeaseCancelled::sign(wrong_id_rec, &holder).unwrap();
    assert_eq!(wrong_id.verify(), Ok(()));
    assert_eq!(
        wrong_id.verify_for_lease(&token),
        Err(LeaseError::CancelMismatch {
            detail: "lease_id does not match token".to_owned(),
        })
    );

    // Negative 3: mismatched domain fails closed with CancelMismatch.
    let mut wrong_domain_rec = base_record.clone();
    wrong_domain_rec.domain = LeaseDomain::GrantHold;
    let wrong_domain = LeaseCancelled::sign(wrong_domain_rec, &holder).unwrap();
    assert_eq!(wrong_domain.verify(), Ok(()));
    assert_eq!(
        wrong_domain.verify_for_lease(&token),
        Err(LeaseError::CancelMismatch {
            detail: "domain does not match token".to_owned(),
        })
    );

    // Negative 4: mismatched resource_id fails closed with CancelMismatch.
    let mut wrong_res_rec = base_record.clone();
    wrong_res_rec.resource_id = "world://beta/cap".to_owned();
    let wrong_res = LeaseCancelled::sign(wrong_res_rec, &holder).unwrap();
    assert_eq!(wrong_res.verify(), Ok(()));
    assert_eq!(
        wrong_res.verify_for_lease(&token),
        Err(LeaseError::CancelMismatch {
            detail: "resource_id does not match token".to_owned(),
        })
    );

    // Negative 5: mismatched issuer_pk fails closed with CancelMismatch.
    let mut wrong_issuer_rec = base_record.clone();
    wrong_issuer_rec.issuer_pk = other_issuer_pk;
    wrong_issuer_rec.cancelled_by_pk = other_issuer_pk;
    let wrong_issuer = LeaseCancelled::sign(wrong_issuer_rec, &other_issuer).unwrap();
    assert_eq!(wrong_issuer.verify(), Ok(()));
    assert_eq!(
        wrong_issuer.verify_for_lease(&token),
        Err(LeaseError::CancelMismatch {
            detail: "issuer_pk does not match token".to_owned(),
        })
    );

    // Negative 6: mismatched holder_pk fails closed with CancelMismatch.
    let mut wrong_holder_rec = base_record;
    wrong_holder_rec.holder_pk = other_holder_pk;
    wrong_holder_rec.cancelled_by_pk = other_holder_pk;
    let wrong_holder = LeaseCancelled::sign(wrong_holder_rec, &other_holder).unwrap();
    assert_eq!(wrong_holder.verify(), Ok(()));
    assert_eq!(
        wrong_holder.verify_for_lease(&token),
        Err(LeaseError::CancelMismatch {
            detail: "holder_pk does not match token".to_owned(),
        })
    );
}

// ---------------------------------------------------------------------------
// Proptest Properties P1..P6
// ---------------------------------------------------------------------------

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    // P1: negotiate_lease clamps TTL and leaves fence unmutated on error (kills M1, M12).
    #[test]
    fn prop_negotiate_clamps_ttl_and_never_panics(
        requested_ttl_ms in any::<u64>(),
        max_ttl_ms in any::<u64>(),
        rtt_margin in 0_u64..100_000,
        initial_epoch in prop_oneof![Just(0_u64), 1_u64..1_000, Just(u64::MAX - 1), Just(u64::MAX)],
    ) {
        let issuer = key_from_seed(1);
        let holder = key_from_seed(2);
        let issuer_pk = issuer.verifying_key().to_bytes();
        let holder_pk = holder.verifying_key().to_bytes();
        let mut req = sample_request(holder_pk, 1, issuer_pk);
        req.requested_ttl_ms = requested_ttl_ms;

        let policy = LeaseNegotiationPolicy {
            max_ttl_ms,
            max_renew_ttl_ms: max_ttl_ms,
            allow_renewal: true,
            allow_delegated_renewal: true,
            rtt_safety_margin_ms: rtt_margin,
        };
        let mut fence = LeaseFence::new(initial_epoch);
        match negotiate_lease(&req, issuer_pk, &mut fence, policy) {
            Ok(grant) => {
                prop_assert!(grant.granted_ttl_ms >= 1);
                prop_assert!(grant.granted_ttl_ms <= requested_ttl_ms);
                prop_assert!(grant.granted_ttl_ms <= max_ttl_ms);
                prop_assert!(grant.granted_ttl_ms <= MAX_LEASE_TTL_MS);
                prop_assert_eq!(grant.epoch, initial_epoch + 1);
                prop_assert_eq!(fence.active_epoch(), initial_epoch + 1);
            }
            Err(_) => {
                prop_assert_eq!(fence.active_epoch(), initial_epoch);
            }
        }
    }

    // P2: Clock-skew immunity & overflow-free LocalLeaseWindow bounds (kills M2).
    #[test]
    fn prop_local_window_clock_skew_and_monotonic_bounds(
        t_a in 0_u64..(u64::MAX / 4),
        t_b in 0_u64..(u64::MAX / 4),
        ttl in 1_u64..=MAX_LEASE_TTL_MS,
        delta in 0_u64..=(MAX_LEASE_TTL_MS / 4),
        margin in any::<u64>(),
    ) {
        let win_a = LocalLeaseWindow::new(t_a, ttl).unwrap();
        let win_b = LocalLeaseWindow::new(t_b, ttl).unwrap();
        prop_assert_eq!(win_a.is_expired(t_a + delta), win_b.is_expired(t_b + delta));
        prop_assert_eq!(win_a.is_expired(t_a + delta), delta >= ttl);
        prop_assert_eq!(win_a.remaining_ms(t_a + delta), win_b.remaining_ms(t_b + delta));
        prop_assert_eq!(win_a.needs_renewal(t_a + delta, margin), win_b.needs_renewal(t_b + delta, margin));
        prop_assert!(win_a.remaining_ms(t_a + delta) <= ttl);
        // Arbitrary near-u64::MAX check never panics.
        let near_max = LocalLeaseWindow::new(u64::MAX.saturating_sub(delta), ttl).unwrap();
        prop_assert!(near_max.remaining_ms(u64::MAX) == 0);
        prop_assert!(near_max.remaining_ms(0) <= ttl);
    }

    // P3: LeaseFence monotonic invariant (kills M3).
    #[test]
    fn prop_lease_fence_rejects_all_stale_epochs(
        steps in prop::collection::vec(1_u64..=50, 1..20),
    ) {
        let mut fence = LeaseFence::new(0);
        let mut current = 0_u64;
        for step in steps {
            let next = current + step;
            prop_assert_eq!(fence.advance_to(next), Ok(()));
            current = next;
            prop_assert_eq!(fence.check_epoch(0), Err(LeaseError::InvalidEpoch));
            prop_assert_eq!(fence.check_epoch(current), Ok(()));
            if current > 1 {
                prop_assert_eq!(
                    fence.check_epoch(current - 1),
                    Err(LeaseError::StaleEpoch {
                        presented: current - 1,
                        active: current,
                    })
                );
            }
        }
        let mut sat = LeaseFence::new(u64::MAX);
        prop_assert_eq!(
            sat.next_epoch(),
            Err(LeaseError::EpochOverflow {
                current_epoch: u64::MAX,
            })
        );
    }

    // P4: Canonical CBOR byte-for-byte round-trip and digest determinism.
    #[test]
    fn prop_canonical_cbor_roundtrip_and_digest_determinism(
        domain_idx in 0_usize..5,
        ttl in 1_u64..=MAX_LEASE_TTL_MS,
        epoch in 1_u64..1_000_000,
        renewable in any::<bool>(),
        with_reason in any::<bool>(),
    ) {
        let issuer = key_from_seed(5);
        let holder = key_from_seed(6);
        let relay = key_from_seed(7);
        let issuer_pk = issuer.verifying_key().to_bytes();
        let holder_pk = holder.verifying_key().to_bytes();
        let relay_pk = relay.verifying_key().to_bytes();
        let domain = LeaseDomain::ALL[domain_idx];
        let lease_id = LeaseId::derive_deterministic(&issuer_pk, domain, "prop-res", epoch);

        let grant = LeaseGrant {
            version: LEASE_WIRE_VERSION,
            lease_id,
            domain,
            resource_id: "prop-res".to_owned(),
            scope_id: "prop-scope".to_owned(),
            scope_digest: scope_digest_for(domain, "prop-res", "prop-scope", b"payload"),
            issuer_pk,
            holder_pk,
            epoch,
            granted_ttl_ms: ttl,
            renewable,
            max_renew_ttl_ms: if renewable { ttl } else { 0 },
            renewer_delegate_pk: renewable.then_some(relay_pk),
        };
        let token = LeaseToken::sign(grant, &issuer).unwrap();
        let bytes = token.to_canonical_cbor().unwrap();
        let decoded = LeaseToken::decode_and_verify(&bytes).unwrap();
        prop_assert_eq!(&decoded, &token);
        prop_assert_eq!(decoded.to_canonical_cbor().unwrap(), bytes);
        prop_assert_eq!(decoded.token_digest().unwrap(), token.token_digest().unwrap());

        if renewable {
            let del = LeaseRenewalDelegate::sign_root(&token, relay_pk, ttl, ttl, &holder).unwrap();
            let d_bytes = del.to_canonical_cbor().unwrap();
            let d_dec = LeaseRenewalDelegate::decode_and_verify(&d_bytes).unwrap();
            prop_assert_eq!(&d_dec, &del);
            prop_assert_eq!(d_dec.to_canonical_cbor().unwrap(), d_bytes);
            prop_assert_eq!(d_dec.delegate_digest().unwrap(), del.delegate_digest().unwrap());
        }

        let cancel = LeaseCancelled::sign(
            LeaseCancelledRecord {
                version: LEASE_WIRE_VERSION,
                lease_id,
                domain,
                resource_id: "prop-res".to_owned(),
                issuer_pk,
                holder_pk,
                cancelled_by_pk: issuer_pk,
                final_epoch: epoch + 1,
                reason: with_reason.then(|| "cancelled".to_owned()),
            },
            &issuer,
        )
        .unwrap();
        let c_bytes = cancel.to_canonical_cbor().unwrap();
        let c_dec = LeaseCancelled::decode_and_verify(&c_bytes).unwrap();
        prop_assert_eq!(&c_dec, &cancel);
        prop_assert_eq!(c_dec.to_canonical_cbor().unwrap(), c_bytes);
        prop_assert_eq!(c_dec.cancel_digest().unwrap(), cancel.cancel_digest().unwrap());
    }

    // P5: Delegate attenuation never widens TTL or depth.
    #[test]
    fn prop_delegate_attenuation_never_widens_ttl_or_depth(
        parent_renew in 1_u64..=100_000,
        parent_del in 1_u64..=100_000,
        child_renew in 0_u64..=120_000,
        child_del in 0_u64..=120_000,
        max_depth in 0_u8..=10,
    ) {
        let issuer = key_from_seed(15);
        let holder = key_from_seed(16);
        let r1 = key_from_seed(17);
        let r2 = key_from_seed(18);
        let issuer_pk = issuer.verifying_key().to_bytes();
        let holder_pk = holder.verifying_key().to_bytes();
        let r1_pk = r1.verifying_key().to_bytes();
        let r2_pk = r2.verifying_key().to_bytes();

        let mut fence = LeaseFence::new(0);
        let grant = negotiate_lease(
            &sample_request(holder_pk, 1, issuer_pk),
            issuer_pk,
            &mut fence,
            LeaseNegotiationPolicy::simple(200_000),
        )
        .unwrap();
        let tok = LeaseToken::sign(grant, &issuer).unwrap();
        let root = LeaseRenewalDelegate::sign_root(&tok, r1_pk, parent_renew, parent_del, &holder).unwrap();

        let res = root.attenuate(r2_pk, child_renew, child_del, max_depth, &r1);
        let should_succeed = child_renew >= 1
            && child_del >= 1
            && child_renew <= parent_renew
            && child_del <= parent_del
            && 2 <= max_depth.min(MAX_RENEWAL_DELEGATION_DEPTH);
        prop_assert_eq!(res.is_ok(), should_succeed);
    }

    // P6: Cancel idempotency & no resurrection after arbitrary renewals (kills M11).
    #[test]
    fn prop_cancel_idempotency_and_no_resurrection(
        renewals in 0_usize..=5,
        cancels in 1_usize..=4,
    ) {
        let issuer = key_from_seed(25);
        let holder = key_from_seed(26);
        let issuer_pk = issuer.verifying_key().to_bytes();
        let holder_pk = holder.verifying_key().to_bytes();

        let mut map = LeaseMap::new(issuer_pk).unwrap();
        let (tok, _) = map
            .issue(
                &sample_request(holder_pk, 1, issuer_pk),
                LeaseNegotiationPolicy::simple(60_000),
                1,
                1_000,
                &issuer,
            )
            .unwrap();
        let mut now = 1_000_u64;
        for _ in 0..renewals {
            now += 1_000;
            let resp = map
                .renew_batch(
                    &RenewBatchRequest {
                        entries: vec![RenewEntryRequest {
                            lease_id: tok.lease_id(),
                            requested_ttl_ms: 30_000,
                            authority: RenewalAuthority::Direct {
                                requester_pk: holder_pk,
                            },
                        }],
                    },
                    now,
                    &issuer,
                )
                .unwrap();
            let is_renewed = matches!(resp.outcomes[0], RenewOutcome::Renewed { .. });
            prop_assert!(is_renewed);
        }
        let last_active_epoch = map.active_fence(tok.lease_id()).unwrap().active_epoch();
        let first_cancel = map.cancel(tok.lease_id(), holder_pk, None, &issuer).unwrap();
        prop_assert!(first_cancel.record.final_epoch > last_active_epoch);

        for _ in 1..cancels {
            let repeat = map.cancel(tok.lease_id(), issuer_pk, None, &issuer).unwrap();
            prop_assert_eq!(&repeat, &first_cancel);
        }

        let after_cancel = map
            .renew_batch(
                &RenewBatchRequest {
                    entries: vec![RenewEntryRequest {
                        lease_id: tok.lease_id(),
                        requested_ttl_ms: 30_000,
                        authority: RenewalAuthority::Direct {
                            requester_pk: holder_pk,
                        },
                    }],
                },
                now + 100,
                &issuer,
            )
            .unwrap();
        let is_cancelled_err = matches!(
            after_cancel.outcomes[0],
            RenewOutcome::Rejected {
                error: LeaseError::LeaseAlreadyCancelled { .. },
                ..
            }
        );
        prop_assert!(is_cancelled_err);
    }
}
