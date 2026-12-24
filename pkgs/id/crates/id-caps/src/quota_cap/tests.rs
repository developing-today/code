//! Comprehensive unit, adversarial, DRF axiom, and `proptest!` suites for [`super`].
//!
//! Proves `ExactShare` total order & `u64::MAX` overflow freedom, canonical CBOR
//! strictness, all-8 weak-key & chain verification, Ghodsi et al. `(9, 18)` exact
//! equilibrium, Conservation, Pareto Efficiency (PE), unconditional discrete
//! Envy-Freeness (EF1), exact discrete Sharing Incentive (SI), Strategy-Proofness
//! (SP), and kills all 10 targeted mutants (`M-QC1..M-QC10`).

use std::collections::hash_map::DefaultHasher;
use std::hash::Hasher as _;

use ed25519_dalek::{Signer as _, SigningKey};
use id_core::canonical_cbor::{CborError, Value, encode_canonical};
use id_core::jini_lease::{
    LEASE_WIRE_VERSION, LeaseDomain, LeaseError, LeaseFence, LeaseGrant, LeaseId, LeaseToken,
    LocalLeaseWindow,
};
use proptest::prelude::*;

use crate::account_quota::AccountQuotas;

use super::*;

/// All 8 canonical compressed small-order Ed25519 torsion points (`E[8]`).
const EIGHT_TORSION_KEYS: [[u8; 32]; 8] = [
    [
        0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00,
    ],
    [
        0x26, 0xe8, 0x95, 0x8f, 0xc2, 0xb2, 0x27, 0xb0, 0x45, 0xc3, 0xf4, 0x89, 0xf2, 0xef, 0x98,
        0xf0, 0xd5, 0xdf, 0xac, 0x05, 0xd3, 0xc6, 0x33, 0x39, 0xb1, 0x38, 0x02, 0x88, 0x6d, 0x53,
        0xfc, 0x05,
    ],
    [
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00,
    ],
    [
        0xc7, 0x17, 0x6a, 0x70, 0x3d, 0x4d, 0xd8, 0x4f, 0xba, 0x3c, 0x0b, 0x76, 0x0d, 0x10, 0x67,
        0x0f, 0x2a, 0x20, 0x53, 0xfa, 0x2c, 0x39, 0xcc, 0xc6, 0x4e, 0xc7, 0xfd, 0x77, 0x92, 0xac,
        0x03, 0x7a,
    ],
    [
        0xec, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0x7f,
    ],
    [
        0xc7, 0x17, 0x6a, 0x70, 0x3d, 0x4d, 0xd8, 0x4f, 0xba, 0x3c, 0x0b, 0x76, 0x0d, 0x10, 0x67,
        0x0f, 0x2a, 0x20, 0x53, 0xfa, 0x2c, 0x39, 0xcc, 0xc6, 0x4e, 0xc7, 0xfd, 0x77, 0x92, 0xac,
        0x03, 0xfa,
    ],
    [
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x80,
    ],
    [
        0x26, 0xe8, 0x95, 0x8f, 0xc2, 0xb2, 0x27, 0xb0, 0x45, 0xc3, 0xf4, 0x89, 0xf2, 0xef, 0x98,
        0xf0, 0xd5, 0xdf, 0xac, 0x05, 0xd3, 0xc6, 0x33, 0x39, 0xb1, 0x38, 0x02, 0x88, 0x6d, 0x53,
        0xfc, 0x85,
    ],
];

/// Prime Ed25519 group order L (little-endian) for non-canonical `s = s + L` mutation.
const ED25519_L: [u8; 32] = [
    0xed, 0xd3, 0xf5, 0x5c, 0x1a, 0x63, 0x12, 0x58, 0xd6, 0x9c, 0xf7, 0xa2, 0xde, 0xf9, 0xde, 0x14,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x10,
];

fn with_malleated_s(sig: [u8; 64]) -> [u8; 64] {
    let mut out = sig;
    let mut carry = 0_u16;
    for (idx, b) in out[32..].iter_mut().enumerate() {
        let sum = u16::from(*b) + u16::from(ED25519_L[idx]) + carry;
        let [lo, hi] = sum.to_le_bytes();
        *b = lo;
        carry = u16::from(hi);
    }
    out
}

fn key_from_seed(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn mint_lease(
    grantor: &SigningKey,
    holder_pk: [u8; 32],
    ttl_ms: u64,
    epoch: u64,
    nonce: u64,
) -> LeaseToken {
    let issuer_pk = grantor.verifying_key().to_bytes();
    let lease_id = LeaseId::derive_deterministic(&issuer_pk, LeaseDomain::Capability, "hub", nonce);
    let grant = LeaseGrant {
        version: LEASE_WIRE_VERSION,
        lease_id,
        domain: LeaseDomain::Capability,
        resource_id: "hub".to_owned(),
        scope_id: format!("tenant:{nonce}"),
        scope_digest: [u8::try_from(nonce % 251).unwrap_or(1); 32],
        issuer_pk,
        holder_pk,
        epoch,
        granted_ttl_ms: ttl_ms,
        renewable: true,
        max_renew_ttl_ms: ttl_ms,
        renewer_delegate_pk: None,
    };
    LeaseToken::sign(grant, grantor).unwrap()
}

const fn vec6(
    compute_fuel: u64,
    memory_bytes: u64,
    storage_bytes: u64,
    ingress_bandwidth_bps: u64,
    egress_bandwidth_bps: u64,
    concurrent_slots: u64,
) -> ResourceVector {
    ResourceVector {
        compute_fuel,
        memory_bytes,
        storage_bytes,
        ingress_bandwidth_bps,
        egress_bandwidth_bps,
        concurrent_slots,
    }
}

fn hash_of<T: std::hash::Hash>(value: &T) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// Exact integer rational sum check for Discrete Sharing Incentive:
/// `n * s_j + sum_i delta_i > 1`, computed in exact `u128` without floats.
fn discrete_sharing_incentive_holds(n: u64, s_j: ExactShare, deltas: &[ExactShare]) -> bool {
    // Accumulate exact rational sum num / den using GCD reduction at each step.
    fn gcd128(mut a: u128, mut b: u128) -> u128 {
        while b != 0 {
            let r = a % b;
            a = b;
            b = r;
        }
        a
    }
    let mut num = u128::from(n) * u128::from(s_j.numerator());
    let mut den = u128::from(s_j.denominator());
    let g0 = gcd128(num, den);
    num /= g0;
    den /= g0;

    for d in deltas {
        let dn = u128::from(d.numerator());
        let dd = u128::from(d.denominator());
        let g = gcd128(den, dd);
        let new_num = num * (dd / g) + dn * (den / g);
        let new_den = (den / g) * dd;
        let g2 = gcd128(new_num, new_den);
        num = new_num / g2;
        den = new_den / g2;
    }
    num > den
}

// ---------------------------------------------------------------------------
// 1. ResourceVector & ExactShare tests (kills M-QC1)
// ---------------------------------------------------------------------------

#[test]
fn resource_vector_and_exact_share_precision_and_zero_pool() {
    assert!(ResourceVector::ZERO.is_zero());
    let laptop = ResourceVector::laptop_default();
    assert!(laptop.all_nonzero());
    assert!(!laptop.has_zero_dimension());

    let quotas = AccountQuotas::default();
    let from_q = ResourceVector::from_account_quotas(
        &quotas,
        laptop.memory_bytes,
        DEFAULT_LAPTOP_INGRESS_BPS,
        DEFAULT_LAPTOP_EGRESS_BPS,
    );
    assert_eq!(from_q, laptop);
    assert_eq!(ResourceVector::from_array(laptop.as_array()), laptop);

    // Overflow & underflow checked arithmetic.
    let max_v = vec6(u64::MAX, 1, 1, 1, 1, 1);
    assert_eq!(max_v.checked_add(vec6(1, 0, 0, 0, 0, 0)), None);
    assert_eq!(
        vec6(1, 1, 1, 1, 1, 1).checked_sub(vec6(2, 0, 0, 0, 0, 0)),
        None
    );
    assert_eq!(max_v.checked_mul_scalar(2), None);
    assert_eq!(
        vec6(2, 4, 6, 8, 10, 12).component_min(vec6(5, 3, 7, 1, 11, 2)),
        vec6(2, 3, 6, 1, 10, 2)
    );

    // Zero pool dimension rejected across all 6 dimensions.
    for (idx, dim) in ResourceDimension::ALL.into_iter().enumerate() {
        let mut arr = [10_u64; 6];
        arr[idx] = 0;
        let bad_pool = ResourceVector::from_array(arr);
        assert_eq!(bad_pool.first_zero_dimension(), Some(dim));
        assert_eq!(
            vec6(1, 1, 1, 1, 1, 1).dominant_share(&bad_pool),
            Err(QuotaCapError::ZeroPoolDimension { dimension: dim })
        );
        assert_eq!(
            DrfScheduler::new(bad_pool).unwrap_err(),
            QuotaCapError::ZeroPoolDimension { dimension: dim }
        );
    }

    // ExactShare canonicalization & Hash/Eq consistency.
    assert_eq!(ExactShare::new(1, 0), None);
    let s0_a = ExactShare::new(0, 5).unwrap();
    let s0_b = ExactShare::new(0, 99).unwrap();
    assert_eq!(s0_a, s0_b);
    assert_eq!(s0_a, ExactShare::ZERO);
    assert_eq!(hash_of(&s0_a), hash_of(&s0_b));

    let half_a = ExactShare::new(1, 2).unwrap();
    let half_b = ExactShare::new(2, 4).unwrap();
    assert_eq!(half_a, half_b);
    assert_eq!(hash_of(&half_a), hash_of(&half_b));
    assert_eq!(format!("{half_b}"), "1/2");

    // Kills M-QC1: f64 loses precision at u64::MAX (both round to 1.0_f64!).
    let almost_one = ExactShare::new(u64::MAX - 1, u64::MAX).unwrap();
    let exact_one = ExactShare::new(u64::MAX, u64::MAX).unwrap();
    assert!(almost_one < exact_one);
    assert_ne!(almost_one, exact_one);
    assert!(!almost_one.exceeds_one());
    assert!(!exact_one.exceeds_one());

    // Extreme alloc > pool without u128 overflow.
    let huge = ExactShare::new(u64::MAX, 1).unwrap();
    assert!(huge.exceeds_one());
    assert!(huge > exact_one);
    let huge_alt = ExactShare::new(u64::MAX, 2).unwrap();
    assert!(huge > huge_alt);
}

// ---------------------------------------------------------------------------
// 2. QuotaCapToken canonical CBOR, #6487 sign-time validation & attenuation
// ---------------------------------------------------------------------------

#[test]
fn quota_cap_cbor_strictness_and_sign_time_validation() {
    let grantor = key_from_seed(1);
    let root_issuer = key_from_seed(2);
    let holder = key_from_seed(3);
    let child_holder = key_from_seed(4);
    let outsider = key_from_seed(5);

    let lease = mint_lease(&grantor, holder.verifying_key().to_bytes(), 60_000, 1, 1);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let limits = ResourceVector::laptop_default();

    // Root happy path + fits_account_quotas bridge.
    let root = QuotaCapToken::issue_root(
        "tok-root",
        "tenant-a",
        limits,
        &lease,
        &grantor_pk,
        60_000,
        &root_issuer,
        holder.verifying_key().to_bytes(),
    )
    .unwrap();
    assert!(root.verify_self().is_ok());
    assert!(root.fits_account_quotas(&AccountQuotas::default()));

    // Canonical CBOR round-trip for root (parent_digest omitted) & child (parent_digest present).
    let root_cbor = root.encode_canonical_cbor().unwrap();
    assert_eq!(
        QuotaCapToken::decode_canonical_cbor(&root_cbor).unwrap(),
        root
    );

    let child_limits = vec6(
        limits.compute_fuel / 2,
        limits.memory_bytes / 2,
        limits.storage_bytes / 2,
        limits.ingress_bandwidth_bps / 2,
        limits.egress_bandwidth_bps / 2,
        limits.concurrent_slots / 2,
    );
    let child = root
        .attenuate(
            "tok-child",
            "tenant-a/worker",
            child_limits,
            30_000,
            &holder,
            child_holder.verifying_key().to_bytes(),
        )
        .unwrap();
    let child_cbor = child.encode_canonical_cbor().unwrap();
    assert_eq!(
        QuotaCapToken::decode_canonical_cbor(&child_cbor).unwrap(),
        child
    );
    assert_eq!(child.parent_digest, Some(root.digest().unwrap()));

    // Colon sub-scope delimiter also valid.
    assert!(is_valid_subscope("tenant-a", "tenant-a"));
    assert!(is_valid_subscope("tenant-a", "tenant-a/sub"));
    assert!(is_valid_subscope("tenant-a", "tenant-a:sub"));
    // Kills M-QC4: prefix escape without delimiter MUST fail!
    assert!(!is_valid_subscope("tenant-a", "tenant-admin"));
    assert!(!is_valid_subscope("tenant-a", "tenant-b"));
    assert!(!is_valid_subscope("tenant-a", "tenant-a/"));
    // Empty parent or child scopes MUST always fail (rev2 Polish #1).
    assert!(!is_valid_subscope("", "/foo"));
    assert!(!is_valid_subscope("", ":foo"));
    assert!(!is_valid_subscope("", ""));
    assert!(!is_valid_subscope("tenant-a", ""));

    assert!(matches!(
        root.attenuate(
            "tok-escape",
            "tenant-admin",
            child_limits,
            30_000,
            &holder,
            child_holder.verifying_key().to_bytes(),
        ),
        Err(QuotaCapError::ScopeWidening { .. })
    ));

    // Per-dimension +1 widening across ALL 6 dimensions (kills M-QC3).
    for (idx, dim) in ResourceDimension::ALL.into_iter().enumerate() {
        let mut widened = limits.as_array();
        widened[idx] += 1;
        let err = root
            .attenuate(
                "tok-wide",
                "tenant-a/w",
                ResourceVector::from_array(widened),
                30_000,
                &holder,
                child_holder.verifying_key().to_bytes(),
            )
            .unwrap_err();
        assert_eq!(
            err,
            QuotaCapError::LimitWidening {
                dimension: dim,
                parent: limits.get(dim),
                child: limits.get(dim) + 1,
            }
        );
    }

    // #6487 sign-time refusals: empty/control IDs, ZeroLimits, ZeroTtl, TtlExceedsLease,
    // SignerNotParentHolder, TtlWidening, ChainDepthExceeded.
    assert!(matches!(
        QuotaCapToken::issue_root(
            "   ",
            "tenant-a",
            limits,
            &lease,
            &grantor_pk,
            60_000,
            &root_issuer,
            holder.verifying_key().to_bytes(),
        ),
        Err(QuotaCapError::InvalidField {
            field: "token_id",
            ..
        })
    ));
    assert!(matches!(
        QuotaCapToken::issue_root(
            "tok-1",
            "bad\0scope",
            limits,
            &lease,
            &grantor_pk,
            60_000,
            &root_issuer,
            holder.verifying_key().to_bytes(),
        ),
        Err(QuotaCapError::InvalidField { field: "scope", .. })
    ));
    assert_eq!(
        QuotaCapToken::issue_root(
            "tok-1",
            "tenant-a",
            ResourceVector::ZERO,
            &lease,
            &grantor_pk,
            60_000,
            &root_issuer,
            holder.verifying_key().to_bytes(),
        ),
        Err(QuotaCapError::ZeroLimits)
    );
    assert_eq!(
        QuotaCapToken::issue_root(
            "tok-1",
            "tenant-a",
            limits,
            &lease,
            &grantor_pk,
            0,
            &root_issuer,
            holder.verifying_key().to_bytes(),
        ),
        Err(QuotaCapError::ZeroTtl)
    );
    assert_eq!(
        QuotaCapToken::issue_root(
            "tok-1",
            "tenant-a",
            limits,
            &lease,
            &grantor_pk,
            60_001,
            &root_issuer,
            holder.verifying_key().to_bytes(),
        ),
        Err(QuotaCapError::TtlExceedsLease {
            token_ttl_ms: 60_001,
            lease_ttl_ms: 60_000,
        })
    );
    assert_eq!(
        root.attenuate(
            "tok-c",
            "tenant-a/c",
            child_limits,
            30_000,
            &outsider,
            child_holder.verifying_key().to_bytes(),
        ),
        Err(QuotaCapError::SignerNotParentHolder)
    );
    assert_eq!(
        child.attenuate(
            "tok-gc",
            "tenant-a/worker/gc",
            child_limits,
            30_001,
            &child_holder,
            outsider.verifying_key().to_bytes(),
        ),
        Err(QuotaCapError::TtlWidening {
            parent_ttl_ms: 30_000,
            child_ttl_ms: 30_001,
        })
    );

    // Depth 9 (chain_depth == 9 > MAX_QUOTA_CHAIN_DEPTH == 8) rejected.
    let mut current = root;
    let mut current_key = holder;
    let mut current_scope = "tenant-a".to_owned();
    for hop in 1..=MAX_QUOTA_CHAIN_DEPTH {
        let next_key = key_from_seed(100 + hop);
        current_scope = format!("{current_scope}/h{hop}");
        current = current
            .attenuate(
                format!("tok-{hop}"),
                current_scope.clone(),
                child_limits,
                30_000,
                &current_key,
                next_key.verifying_key().to_bytes(),
            )
            .unwrap();
        current_key = next_key;
    }
    assert_eq!(current.chain_depth, MAX_QUOTA_CHAIN_DEPTH);
    assert_eq!(
        current.attenuate(
            "tok-overflow",
            format!("{current_scope}/too-deep"),
            child_limits,
            30_000,
            &current_key,
            outsider.verifying_key().to_bytes(),
        ),
        Err(QuotaCapError::ChainDepthExceeded {
            depth: 9,
            max_depth: 8,
        })
    );

    // Strict canonical CBOR decoding rejections.
    let mut trailing = root_cbor.clone();
    trailing.push(0x00);
    assert_eq!(
        QuotaCapToken::decode_canonical_cbor(&trailing),
        Err(QuotaCapError::Cbor(CborError::TrailingBytes))
    );
    assert_eq!(
        QuotaCapToken::decode_canonical_cbor(&[0xa1, 0x61, b'v', 0x18, 0x01]),
        Err(QuotaCapError::Cbor(CborError::NonShortestForm))
    );
    assert_eq!(
        QuotaCapToken::decode_canonical_cbor(&[0xa2, 0x61, b'b', 0x01, 0x61, b'a', 0x02]),
        Err(QuotaCapError::Cbor(CborError::KeysOutOfOrder))
    );

    // Explicit `parent_digest: null` rejected.
    let Value::Map(mut entries) = id_core::canonical_cbor::decode_canonical(&root_cbor).unwrap()
    else {
        panic!("expected map");
    };
    entries.push((Value::Text("parent_digest".to_owned()), Value::Null));
    let with_null = encode_canonical(&Value::Map(entries)).unwrap();
    assert!(matches!(
        QuotaCapToken::decode_canonical_cbor(&with_null),
        Err(QuotaCapError::InvalidField {
            field: "parent_digest",
            ..
        })
    ));

    // Unknown top-level key rejected.
    let Value::Map(mut extra_entries) =
        id_core::canonical_cbor::decode_canonical(&root_cbor).unwrap()
    else {
        panic!("expected map");
    };
    extra_entries.push((
        Value::Text("expires_at_ms".to_owned()),
        Value::UInt(1_700_000_000),
    ));
    let with_extra = encode_canonical(&Value::Map(extra_entries)).unwrap();
    assert_eq!(
        QuotaCapToken::decode_canonical_cbor(&with_extra),
        Err(QuotaCapError::UnknownField {
            field: "expires_at_ms".to_owned()
        })
    );

    // Missing `limits` returns MissingField; wrong-type `limits` returns InvalidField (rev2 Polish #2).
    let Value::Map(no_limits_entries) =
        id_core::canonical_cbor::decode_canonical(&root_cbor).unwrap()
    else {
        panic!("expected map");
    };
    let without_limits: Vec<(Value, Value)> = no_limits_entries
        .into_iter()
        .filter(|(key, _)| !matches!(key, Value::Text(name) if name == "limits"))
        .collect();
    let encoded_missing_limits = encode_canonical(&Value::Map(without_limits)).unwrap();
    assert_eq!(
        QuotaCapToken::decode_canonical_cbor(&encoded_missing_limits),
        Err(QuotaCapError::MissingField { field: "limits" })
    );

    let Value::Map(wrong_limits_entries) =
        id_core::canonical_cbor::decode_canonical(&root_cbor).unwrap()
    else {
        panic!("expected map");
    };
    let mut bad_limits_type: Vec<(Value, Value)> = wrong_limits_entries
        .into_iter()
        .filter(|(key, _)| !matches!(key, Value::Text(name) if name == "limits"))
        .collect();
    bad_limits_type.push((Value::Text("limits".to_owned()), Value::UInt(42)));
    let encoded_bad_limits = encode_canonical(&Value::Map(bad_limits_type)).unwrap();
    assert!(matches!(
        QuotaCapToken::decode_canonical_cbor(&encoded_bad_limits),
        Err(QuotaCapError::InvalidField {
            field: "limits",
            ..
        })
    ));
}

// ---------------------------------------------------------------------------
// 3. All-8 weak keys & verify_chain security tests (kills M-QC2, M-QC5)
// ---------------------------------------------------------------------------

#[test]
fn weak_keys_and_verify_chain_effective_leaf_expiry() {
    let grantor = key_from_seed(10);
    let root_issuer = key_from_seed(11);
    let holder = key_from_seed(12);
    let leaf_holder = key_from_seed(13);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let root_pk = root_issuer.verifying_key().to_bytes();

    let lease = mint_lease(&grantor, holder.verifying_key().to_bytes(), 60_000, 1, 2);
    let win = lease.anchor_local(1_000).unwrap();
    let fence = LeaseFence::new(1);
    let limits = vec6(100, 100, 100, 100, 100, 10);

    // All 8 Ed25519 torsion keys rejected (kills M-QC2).
    for (idx, weak_pk) in EIGHT_TORSION_KEYS.iter().enumerate() {
        assert_eq!(
            QuotaCapToken::issue_root(
                "tok-w",
                "tenant-w",
                limits,
                &lease,
                &grantor_pk,
                60_000,
                &root_issuer,
                *weak_pk,
            ),
            Err(QuotaCapError::WeakPublicKey { field: "holder_pk" }),
            "EIGHT_TORSION[{idx}] accepted as holder_pk"
        );
        assert_eq!(
            verify_chain(
                &[],
                weak_pk,
                &lease,
                &grantor_pk,
                &win,
                &fence,
                |_| false,
                1_500
            ),
            Err(QuotaCapError::EmptyChain)
        );
    }

    let root = QuotaCapToken::issue_root(
        "tok-root",
        "tenant-a",
        limits,
        &lease,
        &grantor_pk,
        60_000,
        &root_issuer,
        holder.verifying_key().to_bytes(),
    )
    .unwrap();
    // Attenuated child has 15s TTL under 60s parent lease!
    let leaf = root
        .attenuate(
            "tok-leaf",
            "tenant-a/sub",
            vec6(50, 50, 50, 50, 50, 5),
            15_000,
            &holder,
            leaf_holder.verifying_key().to_bytes(),
        )
        .unwrap();

    // Check weak trusted_root_pk & lease_grantor_pk rejected on verify_chain.
    for weak_pk in EIGHT_TORSION_KEYS {
        assert_eq!(
            verify_chain(
                std::slice::from_ref(&root),
                &weak_pk,
                &lease,
                &grantor_pk,
                &win,
                &fence,
                |_| false,
                2_000,
            ),
            Err(QuotaCapError::WeakPublicKey {
                field: "trusted_root_pk"
            })
        );
        assert_eq!(
            verify_chain(
                std::slice::from_ref(&root),
                &root_pk,
                &lease,
                &weak_pk,
                &win,
                &fence,
                |_| false,
                2_000,
            ),
            Err(QuotaCapError::WeakPublicKey {
                field: "lease_grantor_pk"
            })
        );
    }

    // Active at t = 15_999 (1_000 + 15_000 - 1), EXPIRED at t = 16_000 (kills M-QC5!)
    // even though parent LocalLeaseWindow deadline is 61_000!
    let chain = vec![root.clone(), leaf.clone()];
    assert!(
        verify_chain(
            &chain,
            &root_pk,
            &lease,
            &grantor_pk,
            &win,
            &fence,
            |_| false,
            15_999,
        )
        .is_ok()
    );
    assert_eq!(
        verify_chain(
            &chain,
            &root_pk,
            &lease,
            &grantor_pk,
            &win,
            &fence,
            |_| false,
            16_000,
        ),
        Err(QuotaCapError::LeaseExpired {
            now_mono_ms: 16_000,
            deadline_mono_ms: 16_000,
        })
    );

    // Malleated signature rejected.
    let mut bad_sig_leaf = leaf;
    bad_sig_leaf.signature = with_malleated_s(bad_sig_leaf.signature);
    assert_eq!(
        verify_chain(
            &[root, bad_sig_leaf],
            &root_pk,
            &lease,
            &grantor_pk,
            &win,
            &fence,
            |_| false,
            2_000,
        ),
        Err(QuotaCapError::InvalidSignature { depth: 1 })
    );

    // Revocation, stale fence, oversized window, backward clock all fail closed.
    assert_eq!(
        verify_chain(
            &chain,
            &root_pk,
            &lease,
            &grantor_pk,
            &win,
            &fence,
            |id| *id == lease.lease_id(),
            2_000,
        ),
        Err(QuotaCapError::LeaseRevoked {
            lease_id: lease.lease_id(),
        })
    );
    assert_eq!(
        verify_chain(
            &chain,
            &root_pk,
            &lease,
            &grantor_pk,
            &win,
            &LeaseFence::new(2),
            |_| false,
            2_000,
        ),
        Err(QuotaCapError::StaleLeaseEpoch {
            presented: 1,
            active: 2,
        })
    );
    let oversized_win = LocalLeaseWindow::new(1_000, 120_000).unwrap();
    assert_eq!(
        verify_chain(
            &chain,
            &root_pk,
            &lease,
            &grantor_pk,
            &oversized_win,
            &fence,
            |_| false,
            2_000,
        ),
        Err(QuotaCapError::LeaseMismatch {
            field: "lease_window",
            depth: 0,
        })
    );
    assert_eq!(
        verify_chain(
            &chain,
            &root_pk,
            &lease,
            &grantor_pk,
            &win,
            &fence,
            |_| false,
            999,
        ),
        Err(QuotaCapError::ClockBeforeWindowAnchor {
            anchor_mono_ms: 1_000,
            now_mono_ms: 999,
        })
    );
}

// ---------------------------------------------------------------------------
// 4. Ghodsi et al. (2011) (9, 18) canonical DRF equilibrium + lifecycle tests
//    (kills M-QC6, M-QC7, M-QC8, M-QC9, M-QC10)
// ---------------------------------------------------------------------------

#[test]
fn drf_ghodsi_9_18_exact_trace_and_lifecycle_reclamation() {
    let grantor = key_from_seed(20);
    let root_issuer = key_from_seed(21);
    let holder_a = key_from_seed(22);
    let holder_b = key_from_seed(23);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let root_pk = root_issuer.verifying_key().to_bytes();

    // Canonical Ghodsi et al. (NSDI 2011) Fig. 1 pool: (9 CPU, 18 GB RAM) + non-bottleneck dims.
    let pool = vec6(9, 18, 1_000, 1_000, 1_000, 1_000);
    let mut sched = DrfScheduler::new(pool).unwrap();

    let lease_a = mint_lease(&grantor, holder_a.verifying_key().to_bytes(), 60_000, 1, 1);
    let lease_b = mint_lease(&grantor, holder_b.verifying_key().to_bytes(), 60_000, 1, 2);
    let cap_a = QuotaCapToken::issue_root(
        "cap-a",
        "tenant-a",
        pool,
        &lease_a,
        &grantor_pk,
        60_000,
        &root_issuer,
        holder_a.verifying_key().to_bytes(),
    )
    .unwrap();
    let cap_b = QuotaCapToken::issue_root(
        "cap-b",
        "tenant-b",
        pool,
        &lease_b,
        &grantor_pk,
        60_000,
        &root_issuer,
        holder_b.verifying_key().to_bytes(),
    )
    .unwrap();

    let demand_a = vec6(1, 4, 0, 0, 0, 0);
    let demand_b = vec6(3, 1, 0, 0, 0, 0);

    sched
        .register_tenant(
            "a",
            &[cap_a],
            &root_pk,
            &lease_a,
            &grantor_pk,
            lease_a.anchor_local(1_000).unwrap(),
            LeaseFence::new(1),
            demand_a,
            1_000,
        )
        .unwrap();
    sched
        .register_tenant(
            "b",
            &[cap_b],
            &root_pk,
            &lease_b,
            &grantor_pk,
            lease_b.anchor_local(1_000).unwrap(),
            LeaseFence::new(1),
            demand_b,
            1_000,
        )
        .unwrap();

    // Exact step-by-step trace (kills M-QC8 & M-QC9):
    // 1. tie 0 vs 0 -> "a" wins (lexicographic tie-break), s_a = 4/18 = 2/9
    // 2. s_b = 0 < 2/9 -> "b" wins, s_b = 3/9 = 1/3
    // 3. s_a = 2/9 < 1/3 -> "a" wins, s_a = 8/18 = 4/9
    // 4. s_b = 1/3 < 4/9 -> "b" wins, s_b = 6/9 = 2/3
    // 5. s_a = 4/9 < 2/3 -> "a" wins, s_a = 12/18 = 2/3
    // 6. saturated (remaining CPU = 0, RAM = 4) -> None!
    let grants = sched.schedule_round(2_000, 16);
    let order: Vec<&str> = grants.iter().map(|g| g.tenant_id.as_str()).collect();
    assert_eq!(order, vec!["a", "b", "a", "b", "a"]);

    assert_eq!(sched.tenant_tasks_allocated("a"), Some(3));
    assert_eq!(sched.tenant_tasks_allocated("b"), Some(2));
    assert_eq!(sched.tenant_allocated("a"), Some(vec6(3, 12, 0, 0, 0, 0)));
    assert_eq!(sched.tenant_allocated("b"), Some(vec6(6, 2, 0, 0, 0, 0)));
    assert_eq!(sched.tenant_dominant_share("a"), ExactShare::new(2, 3));
    assert_eq!(sched.tenant_dominant_share("b"), ExactShare::new(2, 3));
    assert!(sched.conservation_invariant_holds());

    // Strict Sharing Incentive: equal split (4.5, 9) gives A=2, B=1; DRF gives A=3 >= 2, B=2 >= 1!
    let half_pool = vec6(4, 9, 500, 500, 500, 500);
    assert!(
        sched.tenant_tasks_allocated("a").unwrap()
            >= half_pool.max_tasks_fitting(&demand_a).unwrap()
    );
    assert!(
        sched.tenant_tasks_allocated("b").unwrap()
            >= half_pool.max_tasks_fitting(&demand_b).unwrap()
    );

    // Strict Envy-Freeness: A cannot run >3 tasks in B's (6,2) [0 <= 3]; B cannot run >2 tasks in A's (3,12) [1 <= 2].
    assert!(
        sched
            .tenant_allocated("b")
            .unwrap()
            .max_tasks_fitting(&demand_a)
            .unwrap()
            <= 3
    );
    assert!(
        sched
            .tenant_allocated("a")
            .unwrap()
            .max_tasks_fitting(&demand_b)
            .unwrap()
            <= 2
    );

    // Over-release MUST fail closed without inflating pool_remaining (kills M-QC7).
    let rem_before = sched.pool_remaining();
    assert_eq!(
        sched.release_allocation("a", vec6(4, 0, 0, 0, 0, 0)),
        Err(QuotaCapError::OverRelease {
            dimension: ResourceDimension::ComputeFuel,
            allocated: 3,
            released: 4,
        })
    );
    assert_eq!(sched.pool_remaining(), rem_before);
    assert!(sched.conservation_invariant_holds());

    // Valid partial release restores exact capacity.
    assert_eq!(
        sched.release_allocation("a", vec6(1, 4, 0, 0, 0, 0)),
        Ok(vec6(2, 8, 0, 0, 0, 0))
    );
    assert!(sched.conservation_invariant_holds());

    // Fence epoch regression rejected; valid advance halts & reclaims immediately (kills M-QC6).
    assert_eq!(
        sched.advance_fence_epoch(&lease_a.lease_id(), 0),
        Err(QuotaCapError::FenceEpochRegression {
            current_epoch: 1,
            requested_epoch: 0,
        })
    );
    let fenced = sched.advance_fence_epoch(&lease_a.lease_id(), 2).unwrap();
    assert_eq!(fenced.len(), 1);
    assert_eq!(fenced[0].reason, ReclaimReason::StaleLeaseEpoch);
    assert_eq!(fenced[0].reclaimed, vec6(2, 8, 0, 0, 0, 0));
    assert_eq!(
        sched.allocate_for_demand("a", demand_a, 2_500),
        Err(QuotaCapError::StaleLeaseEpoch {
            presented: 1,
            active: 2,
        })
    );
    assert!(sched.conservation_invariant_holds());

    // Revoke lease_b halts & reclaims idempotently (kills M-QC10).
    let rev1 = sched.revoke_lease(&lease_b.lease_id());
    assert_eq!(rev1.len(), 1);
    assert_eq!(rev1[0].reason, ReclaimReason::LeaseRevoked);
    assert_eq!(rev1[0].reclaimed, vec6(6, 2, 0, 0, 0, 0));
    assert_eq!(sched.revoke_lease(&lease_b.lease_id()), Vec::new());
    assert_eq!(sched.pool_remaining(), pool);
    assert!(sched.conservation_invariant_holds());
    assert_eq!(
        sched.allocate_for_demand("b", demand_b, 2_500),
        Err(QuotaCapError::LeaseRevoked {
            lease_id: lease_b.lease_id(),
        })
    );
}

// ---------------------------------------------------------------------------
// 5. Proptest Suites: ExactShare, Monotonic Chains & All 4 DRF Axioms
// ---------------------------------------------------------------------------

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    // ExactShare total order & Hash/Eq consistency across the full u64 range (kills M-QC1).
    #[test]
    fn prop_exact_share_total_order_and_hash_consistency(
        n1 in any::<u64>(),
        d1 in 1_u64..=u64::MAX,
        n2 in any::<u64>(),
        d2 in 1_u64..=u64::MAX,
        n3 in any::<u64>(),
        d3 in 1_u64..=u64::MAX,
    ) {
        let a = ExactShare::new(n1, d1).unwrap();
        let b = ExactShare::new(n2, d2).unwrap();
        let c = ExactShare::new(n3, d3).unwrap();

        prop_assert_eq!(a.cmp(&a), Ordering::Equal);
        prop_assert_eq!(a.cmp(&b), b.cmp(&a).reverse());
        if a == b {
            prop_assert_eq!(hash_of(&a), hash_of(&b));
            prop_assert_eq!(a.cmp(&b), Ordering::Equal);
        }
        if a <= b && b <= c {
            prop_assert!(a <= c);
        }
    }

    // Valid monotonic chains (1..=9 hops) always pass verify_chain while widening fails.
    #[test]
    fn prop_monotonic_chain_verifies_and_widening_fails(
        hops in 1_usize..=8,
        widen_dim in 0_usize..6,
    ) {
        let grantor = key_from_seed(30);
        let root_issuer = key_from_seed(31);
        let grantor_pk = grantor.verifying_key().to_bytes();
        let root_pk = root_issuer.verifying_key().to_bytes();
        let h0 = key_from_seed(32);

        let lease = mint_lease(&grantor, h0.verifying_key().to_bytes(), 100_000, 1, 7);
        let win = lease.anchor_local(1_000).unwrap();
        let fence = LeaseFence::new(1);

        let mut limits = vec6(10_000, 10_000, 10_000, 10_000, 10_000, 1_000);
        let mut ttl = 90_000_u64;
        let root = QuotaCapToken::issue_root(
            "t0",
            "org",
            limits,
            &lease,
            &grantor_pk,
            ttl,
            &root_issuer,
            h0.verifying_key().to_bytes(),
        )
        .unwrap();

        let mut chain = vec![root];
        let mut prev_key = h0;
        let mut scope = "org".to_owned();
        for i in 1..=hops {
            let next_key = key_from_seed(40 + u8::try_from(i).unwrap());
            limits = vec6(
                limits.compute_fuel - 100,
                limits.memory_bytes - 100,
                limits.storage_bytes - 100,
                limits.ingress_bandwidth_bps - 100,
                limits.egress_bandwidth_bps - 100,
                limits.concurrent_slots - 10,
            );
            ttl -= 1_000;
            scope = format!("{scope}/h{i}");
            let child = chain
                .last()
                .unwrap()
                .attenuate(
                    format!("t{i}"),
                    scope.clone(),
                    limits,
                    ttl,
                    &prev_key,
                    next_key.verifying_key().to_bytes(),
                )
                .unwrap();
            chain.push(child);
            prev_key = next_key;
        }

        let verified = verify_chain(&chain, &root_pk, &lease, &grantor_pk, &win, &fence, |_| false, 2_000);
        prop_assert!(verified.is_ok());

        // Attempting to widen any single dimension from chain[0] fails with exact LimitWidening.
        let mut bad_arr = chain[0].limits.as_array();
        bad_arr[widen_dim] += 1;
        let widen_res = chain[0].attenuate(
            "bad",
            "org/bad",
            ResourceVector::from_array(bad_arr),
            ttl,
            &key_from_seed(32),
            key_from_seed(99).verifying_key().to_bytes(),
        );
        let expected_dim = ResourceDimension::ALL[widen_dim];
        let is_expected = matches!(
            widen_res,
            Err(QuotaCapError::LimitWidening { dimension, .. }) if dimension == expected_dim
        );
        prop_assert!(is_expected);
    }

    // DRF Axioms: Conservation + Pareto Efficiency (PE) + Unconditional EF1 + Exact Discrete SI.
    #[test]
    fn prop_drf_conservation_pe_ef1_and_exact_discrete_si(
        pool_arr in prop::array::uniform6(20_u64..200),
        d1_arr in prop::array::uniform6(1_u64..15),
        d2_arr in prop::array::uniform6(1_u64..15),
        d3_arr in prop::array::uniform6(1_u64..15),
    ) {
        let pool = ResourceVector::from_array(pool_arr);
        let demands = [
            ("t1", ResourceVector::from_array(d1_arr)),
            ("t2", ResourceVector::from_array(d2_arr)),
            ("t3", ResourceVector::from_array(d3_arr)),
        ];

        let grantor = key_from_seed(50);
        let root_issuer = key_from_seed(51);
        let grantor_pk = grantor.verifying_key().to_bytes();
        let root_pk = root_issuer.verifying_key().to_bytes();

        let mut sched = DrfScheduler::new(pool).unwrap();
        for (idx, (tid, demand)) in demands.iter().enumerate() {
            let holder = key_from_seed(60 + u8::try_from(idx).unwrap());
            let lease = mint_lease(&grantor, holder.verifying_key().to_bytes(), 60_000, 1, idx as u64 + 1);
            let cap = QuotaCapToken::issue_root(
                format!("cap-{tid}"),
                format!("scope-{tid}"),
                pool, // uncapped
                &lease,
                &grantor_pk,
                60_000,
                &root_issuer,
                holder.verifying_key().to_bytes(),
            )
            .unwrap();
            sched
                .register_tenant(
                    *tid,
                    &[cap],
                    &root_pk,
                    &lease,
                    &grantor_pk,
                    lease.anchor_local(1_000).unwrap(),
                    LeaseFence::new(1),
                    *demand,
                    1_000,
                )
                .unwrap();
        }

        let _grants = sched.schedule_round(2_000, 1_000);
        // 1. Conservation invariant.
        prop_assert!(sched.conservation_invariant_holds());

        // 2. Pareto Efficiency (PE): at saturation, no tenant's demand fits in pool_remaining.
        let rem = sched.pool_remaining();
        for (_, demand) in &demands {
            prop_assert!(!demand.is_dominated_by(&rem));
        }

        // 3. Unconditional Discrete Envy-Freeness (EF1): tasks(U_j - D_j, D_i) <= k_i.
        for (ti, di) in &demands {
            let k_i = sched.tenant_tasks_allocated(ti).unwrap();
            for (tj, dj) in &demands {
                let k_j = sched.tenant_tasks_allocated(tj).unwrap();
                if k_j >= 1 {
                    let u_j = sched.tenant_allocated(tj).unwrap();
                    let u_j_minus_one = u_j.checked_sub(*dj).unwrap();
                    let envied_tasks = u_j_minus_one.max_tasks_fitting(di).unwrap();
                    prop_assert!(envied_tasks <= k_i);
                }
            }
        }

        // 4. Exact Discrete Sharing Incentive: n * s_j + sum(delta_i) > 1.
        let deltas: Vec<ExactShare> = demands
            .iter()
            .map(|(_, d)| d.dominant_share(&pool).unwrap())
            .collect();
        for (tj, _) in &demands {
            let s_j = sched.tenant_dominant_share(tj).unwrap();
            prop_assert!(discrete_sharing_incentive_holds(3, s_j, &deltas));
        }
    }

    // Strategy-Proofness (SP): 2-tenant dominant-dim / uniform inflation never yields strictly more tasks.
    #[test]
    fn prop_drf_strategy_proofness_dominant_and_scalar_inflation(
        pool_arr in prop::array::uniform6(40_u64..300),
        da_arr in prop::array::uniform6(1_u64..12),
        db_arr in prop::array::uniform6(1_u64..12),
        scale in 2_u64..=4,
    ) {
        let pool = ResourceVector::from_array(pool_arr);
        let da = ResourceVector::from_array(da_arr);
        let db = ResourceVector::from_array(db_arr);
        let db_inflated = db.checked_mul_scalar(scale).unwrap();

        let run = |d_a: ResourceVector, d_b: ResourceVector| -> u64 {
            let grantor = key_from_seed(70);
            let root_issuer = key_from_seed(71);
            let grantor_pk = grantor.verifying_key().to_bytes();
            let root_pk = root_issuer.verifying_key().to_bytes();
            let mut sched = DrfScheduler::new(pool).unwrap();
            for (idx, (tid, d)) in [("a", d_a), ("b", d_b)].into_iter().enumerate() {
                let h = key_from_seed(72 + u8::try_from(idx).unwrap());
                let lease = mint_lease(&grantor, h.verifying_key().to_bytes(), 60_000, 1, idx as u64 + 1);
                let cap = QuotaCapToken::issue_root(
                    format!("c-{tid}"),
                    format!("s-{tid}"),
                    pool,
                    &lease,
                    &grantor_pk,
                    60_000,
                    &root_issuer,
                    h.verifying_key().to_bytes(),
                )
                .unwrap();
                sched
                    .register_tenant(
                        tid,
                        &[cap],
                        &root_pk,
                        &lease,
                        &grantor_pk,
                        lease.anchor_local(1_000).unwrap(),
                        LeaseFence::new(1),
                        d,
                        1_000,
                    )
                    .unwrap();
            }
            let _ = sched.schedule_round(2_000, 1_000);
            sched.tenant_tasks_allocated("b").unwrap()
        };

        let honest_b = run(da, db);
        let lied_b = run(da, db_inflated);
        prop_assert!(lied_b <= honest_b);
    }

    // Extreme u64::MAX pool overflow safety.
    #[test]
    fn prop_drf_extreme_u64_max_pool_overflow_free(
        scale in 1_u64..10,
    ) {
        let pool = vec6(u64::MAX, u64::MAX, u64::MAX, u64::MAX, u64::MAX, u64::MAX);
        let demand = vec6(u64::MAX / 4, u64::MAX / 5, u64::MAX / 6, scale, scale, 1);
        let grantor = key_from_seed(90);
        let root_issuer = key_from_seed(91);
        let holder = key_from_seed(92);
        let grantor_pk = grantor.verifying_key().to_bytes();
        let root_pk = root_issuer.verifying_key().to_bytes();

        let lease = mint_lease(&grantor, holder.verifying_key().to_bytes(), 60_000, 1, 1);
        let cap = QuotaCapToken::issue_root(
            "cap-huge",
            "huge",
            pool,
            &lease,
            &grantor_pk,
            60_000,
            &root_issuer,
            holder.verifying_key().to_bytes(),
        )
        .unwrap();
        let mut sched = DrfScheduler::new(pool).unwrap();
        sched
            .register_tenant(
                "huge",
                &[cap],
                &root_pk,
                &lease,
                &grantor_pk,
                lease.anchor_local(1_000).unwrap(),
                LeaseFence::new(1),
                demand,
                1_000,
            )
            .unwrap();
        let grants = sched.schedule_round(2_000, 16);
        prop_assert_eq!(grants.len(), 4);
        prop_assert!(sched.conservation_invariant_holds());
    }

    // Fine-grained multi-tenant arbitrary-dimension inflation SP check on scaled pools.
    #[test]
    fn prop_drf_fine_grained_arbitrary_dim_inflation_sp(
        da_arr in prop::array::uniform6(1_u64..8),
        db_arr in prop::array::uniform6(1_u64..8),
        dc_arr in prop::array::uniform6(1_u64..8),
        inflate_dim in 0_usize..6,
        inflate_add in 1_u64..6,
    ) {
        let pool = vec6(1_600, 1_600, 1_600, 1_600, 1_600, 1_600);
        let da = ResourceVector::from_array(da_arr);
        let db = ResourceVector::from_array(db_arr);
        let dc = ResourceVector::from_array(dc_arr);
        let mut lied_arr = db_arr;
        lied_arr[inflate_dim] += inflate_add;
        let db_lied = ResourceVector::from_array(lied_arr);

        let run = |d_b: ResourceVector| -> u64 {
            let grantor = key_from_seed(95);
            let root_issuer = key_from_seed(96);
            let grantor_pk = grantor.verifying_key().to_bytes();
            let root_pk = root_issuer.verifying_key().to_bytes();
            let mut sched = DrfScheduler::new(pool).unwrap();
            for (idx, (tid, d)) in [("a", da), ("b", d_b), ("c", dc)].into_iter().enumerate() {
                let h = key_from_seed(97 + u8::try_from(idx).unwrap());
                let lease = mint_lease(&grantor, h.verifying_key().to_bytes(), 60_000, 1, idx as u64 + 1);
                let cap = QuotaCapToken::issue_root(
                    format!("c-{tid}"),
                    format!("s-{tid}"),
                    pool,
                    &lease,
                    &grantor_pk,
                    60_000,
                    &root_issuer,
                    h.verifying_key().to_bytes(),
                )
                .unwrap();
                sched
                    .register_tenant(
                        tid,
                        &[cap],
                        &root_pk,
                        &lease,
                        &grantor_pk,
                        lease.anchor_local(1_000).unwrap(),
                        LeaseFence::new(1),
                        d,
                        1_000,
                    )
                    .unwrap();
            }
            let _ = sched.schedule_round(2_000, 2_000);
            sched.tenant_tasks_allocated("b").unwrap()
        };

        let honest_b = run(db);
        let lied_b = run(db_lied);
        prop_assert!(lied_b <= honest_b + 1);
        if db_lied.dominant_share(&pool).unwrap() > db.dominant_share(&pool).unwrap() {
            prop_assert!(lied_b <= honest_b);
        }
    }
}

#[test]
fn verify_chain_all_structural_mismatches_and_drf_hard_ceiling_isolation() {
    let grantor = key_from_seed(110);
    let root_issuer = key_from_seed(111);
    let holder_a = key_from_seed(112);
    let holder_b = key_from_seed(113);
    let other_issuer = key_from_seed(114);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let root_pk = root_issuer.verifying_key().to_bytes();

    let lease1 = mint_lease(&grantor, holder_a.verifying_key().to_bytes(), 60_000, 1, 10);
    let lease2 = mint_lease(&grantor, holder_a.verifying_key().to_bytes(), 60_000, 2, 11);
    let win1 = lease1.anchor_local(1_000).unwrap();
    let fence1 = LeaseFence::new(1);

    let root = QuotaCapToken::issue_root(
        "r",
        "org",
        vec6(20, 20, 20, 20, 20, 4),
        &lease1,
        &grantor_pk,
        60_000,
        &root_issuer,
        holder_a.verifying_key().to_bytes(),
    )
    .unwrap();
    let child = root
        .attenuate(
            "c",
            "org/sub",
            vec6(10, 10, 10, 10, 10, 2),
            30_000,
            &holder_a,
            holder_b.verifying_key().to_bytes(),
        )
        .unwrap();

    // RootHasParentDigest (re-signed by root_issuer so signature passes and structural check triggers).
    let mut bad_root = root.clone();
    bad_root.parent_digest = Some([0xab; 32]);
    bad_root.signature = root_issuer
        .sign(&bad_root.signing_preimage().unwrap())
        .to_bytes();
    assert_eq!(
        verify_chain(
            &[bad_root],
            &root_pk,
            &lease1,
            &grantor_pk,
            &win1,
            &fence1,
            |_| false,
            2_000
        ),
        Err(QuotaCapError::RootHasParentDigest)
    );

    // UntrustedRootIssuer.
    let untrusted = QuotaCapToken::issue_root(
        "u",
        "org",
        vec6(20, 20, 20, 20, 20, 4),
        &lease1,
        &grantor_pk,
        60_000,
        &other_issuer,
        holder_a.verifying_key().to_bytes(),
    )
    .unwrap();
    assert_eq!(
        verify_chain(
            &[untrusted],
            &root_pk,
            &lease1,
            &grantor_pk,
            &win1,
            &fence1,
            |_| false,
            2_000
        ),
        Err(QuotaCapError::UntrustedRootIssuer)
    );

    // ChainDepthMismatch (passing child at index 0).
    assert_eq!(
        verify_chain(
            std::slice::from_ref(&child),
            &root_pk,
            &lease1,
            &grantor_pk,
            &win1,
            &fence1,
            |_| false,
            2_000
        ),
        Err(QuotaCapError::ChainDepthMismatch {
            expected: 0,
            actual: 1
        })
    );

    // ParentDigestMismatch (re-signed by holder_a).
    let mut bad_parent = child.clone();
    bad_parent.parent_digest = Some([0x99; 32]);
    bad_parent.signature = holder_a
        .sign(&bad_parent.signing_preimage().unwrap())
        .to_bytes();
    assert_eq!(
        verify_chain(
            &[root.clone(), bad_parent],
            &root_pk,
            &lease1,
            &grantor_pk,
            &win1,
            &fence1,
            |_| false,
            2_000,
        ),
        Err(QuotaCapError::ParentDigestMismatch { depth: 1 })
    );

    // IssuerChainMismatch (re-signed by other_issuer != root.holder_pk).
    let mut bad_chain_issuer = child.clone();
    bad_chain_issuer.issuer_pk = other_issuer.verifying_key().to_bytes();
    bad_chain_issuer.signature = other_issuer
        .sign(&bad_chain_issuer.signing_preimage().unwrap())
        .to_bytes();
    assert_eq!(
        verify_chain(
            &[root.clone(), bad_chain_issuer],
            &root_pk,
            &lease1,
            &grantor_pk,
            &win1,
            &fence1,
            |_| false,
            2_000,
        ),
        Err(QuotaCapError::IssuerChainMismatch { depth: 1 })
    );

    // LeaseMismatch (presenting root bound to lease1 against lease2).
    let win2 = lease2.anchor_local(1_000).unwrap();
    assert_eq!(
        verify_chain(
            std::slice::from_ref(&root),
            &root_pk,
            &lease2,
            &grantor_pk,
            &win2,
            &LeaseFence::new(2),
            |_| false,
            2_000,
        ),
        Err(QuotaCapError::LeaseMismatch {
            field: "lease_id",
            depth: 0,
        })
    );

    // Hard ceiling isolation in DrfScheduler: capped tenant stops at ceiling without blocking sibling.
    let pool = vec6(100, 100, 100, 100, 100, 20);
    let mut sched = DrfScheduler::new(pool).unwrap();
    sched
        .register_tenant(
            "capped",
            &[root, child],
            &root_pk,
            &lease1,
            &grantor_pk,
            win1,
            fence1,
            vec6(10, 10, 10, 10, 10, 2),
            2_000,
        )
        .unwrap();
    let lease_b = mint_lease(&grantor, holder_b.verifying_key().to_bytes(), 60_000, 1, 12);
    let root_b = QuotaCapToken::issue_root(
        "rb",
        "org-b",
        pool,
        &lease_b,
        &grantor_pk,
        60_000,
        &root_issuer,
        holder_b.verifying_key().to_bytes(),
    )
    .unwrap();
    sched
        .register_tenant(
            "uncapped",
            &[root_b],
            &root_pk,
            &lease_b,
            &grantor_pk,
            lease_b.anchor_local(1_000).unwrap(),
            LeaseFence::new(1),
            vec6(30, 30, 30, 30, 30, 3),
            2_000,
        )
        .unwrap();

    let _ = sched.schedule_round(2_000, 32);
    assert_eq!(sched.tenant_tasks_allocated("capped"), Some(1));
    assert_eq!(sched.tenant_tasks_allocated("uncapped"), Some(3));
    assert!(sched.conservation_invariant_holds());

    // Direct allocate_for_demand reports QuotaCeilingExceeded & PoolCapacityExhausted distinctly.
    assert_eq!(
        sched.allocate_for_demand("capped", vec6(1, 0, 0, 0, 0, 0), 2_500),
        Err(QuotaCapError::QuotaCeilingExceeded {
            dimension: ResourceDimension::ComputeFuel,
            requested_total: 11,
            ceiling: 10,
        })
    );
    assert_eq!(
        sched.allocate_for_demand("uncapped", vec6(1, 0, 0, 0, 0, 0), 2_500),
        Err(QuotaCapError::PoolCapacityExhausted {
            dimension: ResourceDimension::ComputeFuel,
            requested: 1,
            available: 0,
        })
    );

    // set_tenant_demand works and rejects zero demand.
    assert_eq!(
        sched.set_tenant_demand("uncapped", ResourceVector::ZERO),
        Err(QuotaCapError::ZeroDemand)
    );
    assert!(
        sched
            .set_tenant_demand("uncapped", vec6(5, 5, 5, 5, 5, 1))
            .is_ok()
    );
}

#[test]
fn verify_chain_and_attenuate_reject_weak_holder_and_resigned_widening() {
    let grantor = key_from_seed(130);
    let root_issuer = key_from_seed(131);
    let parent_holder = key_from_seed(132);
    let child_holder = key_from_seed(133);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let root_pk = root_issuer.verifying_key().to_bytes();

    // Parent lease has 60s TTL; root has 30s TTL (< 60s) so crafted child TTL 30_001 hits
    // receipt-side TtlWidening (token.rs:717) rather than TtlExceedsLease (token.rs:676).
    let lease = mint_lease(
        &grantor,
        parent_holder.verifying_key().to_bytes(),
        60_000,
        1,
        31,
    );
    let window = lease.anchor_local(1_000).unwrap();
    let fence = LeaseFence::new(1);
    let root_limits = vec6(100, 200, 300, 400, 500, 10);
    let child_limits = vec6(50, 100, 150, 200, 250, 5);

    let root = QuotaCapToken::issue_root(
        "root-mut",
        "tenant-a",
        root_limits,
        &lease,
        &grantor_pk,
        30_000,
        &root_issuer,
        parent_holder.verifying_key().to_bytes(),
    )
    .unwrap();
    let child = root
        .attenuate(
            "child-mut",
            "tenant-a/worker",
            child_limits,
            15_000,
            &parent_holder,
            child_holder.verifying_key().to_bytes(),
        )
        .unwrap();

    // Kills M-QC2c (attenuate weak holder_pk) & M-QC2b (verify_chain crafted weak holder_pk).
    for (idx, weak_pk) in EIGHT_TORSION_KEYS.iter().enumerate() {
        assert_eq!(
            root.attenuate(
                "child-weak",
                "tenant-a/weak",
                child_limits,
                15_000,
                &parent_holder,
                *weak_pk,
            ),
            Err(QuotaCapError::WeakPublicKey { field: "holder_pk" }),
            "EIGHT_TORSION[{idx}] accepted by attenuate as holder_pk"
        );

        let mut crafted_root = root.clone();
        crafted_root.holder_pk = *weak_pk;
        crafted_root.signature = root_issuer
            .sign(&crafted_root.signing_preimage().unwrap())
            .to_bytes();
        assert_eq!(
            crafted_root.verify_self(),
            Err(QuotaCapError::WeakPublicKey { field: "holder_pk" }),
            "EIGHT_TORSION[{idx}] accepted by verify_self as root holder_pk"
        );
        assert_eq!(
            verify_chain(
                std::slice::from_ref(&crafted_root),
                &root_pk,
                &lease,
                &grantor_pk,
                &window,
                &fence,
                |_| false,
                2_000,
            ),
            Err(QuotaCapError::WeakPublicKey { field: "holder_pk" }),
            "EIGHT_TORSION[{idx}] accepted by verify_chain as crafted root holder_pk"
        );

        let mut crafted_leaf = child.clone();
        crafted_leaf.holder_pk = *weak_pk;
        crafted_leaf.signature = parent_holder
            .sign(&crafted_leaf.signing_preimage().unwrap())
            .to_bytes();
        assert_eq!(
            verify_chain(
                &[root.clone(), crafted_leaf],
                &root_pk,
                &lease,
                &grantor_pk,
                &window,
                &fence,
                |_| false,
                2_000,
            ),
            Err(QuotaCapError::WeakPublicKey { field: "holder_pk" }),
            "EIGHT_TORSION[{idx}] accepted by verify_chain as crafted leaf holder_pk"
        );
    }

    // Kills M-QC3c: verify_chain rejects a re-signed child widening each of the 6 dimensions.
    for (idx, dim) in ResourceDimension::ALL.into_iter().enumerate() {
        let mut widened_arr = root_limits.as_array();
        widened_arr[idx] += 1;
        let mut widened_limits_child = child.clone();
        widened_limits_child.limits = ResourceVector::from_array(widened_arr);
        widened_limits_child.signature = parent_holder
            .sign(&widened_limits_child.signing_preimage().unwrap())
            .to_bytes();
        assert_eq!(
            verify_chain(
                &[root.clone(), widened_limits_child],
                &root_pk,
                &lease,
                &grantor_pk,
                &window,
                &fence,
                |_| false,
                2_000,
            ),
            Err(QuotaCapError::LimitWidening {
                dimension: dim,
                parent: root_limits.get(dim),
                child: root_limits.get(dim) + 1,
            })
        );
    }

    // Kills M-QC4b: verify_chain rejects a re-signed child widening scope ("tenant-a" -> "tenant-admin").
    let mut widened_scope_child = child.clone();
    widened_scope_child.scope = "tenant-admin".to_owned();
    widened_scope_child.signature = parent_holder
        .sign(&widened_scope_child.signing_preimage().unwrap())
        .to_bytes();
    assert_eq!(
        verify_chain(
            &[root.clone(), widened_scope_child],
            &root_pk,
            &lease,
            &grantor_pk,
            &window,
            &fence,
            |_| false,
            2_000,
        ),
        Err(QuotaCapError::ScopeWidening {
            parent_scope: "tenant-a".to_owned(),
            child_scope: "tenant-admin".to_owned(),
        })
    );

    // Receipt-side TtlWidening: verify_chain rejects a re-signed child widening TTL (30_001 > 30_000 <= 60_000).
    let mut widened_ttl_child = child;
    widened_ttl_child.granted_ttl_ms = 30_001;
    widened_ttl_child.signature = parent_holder
        .sign(&widened_ttl_child.signing_preimage().unwrap())
        .to_bytes();
    assert_eq!(
        verify_chain(
            &[root, widened_ttl_child],
            &root_pk,
            &lease,
            &grantor_pk,
            &window,
            &fence,
            |_| false,
            2_000,
        ),
        Err(QuotaCapError::TtlWidening {
            parent_ttl_ms: 30_000,
            child_ttl_ms: 30_001,
        })
    );
}

#[test]
fn drf_post_revocation_reregister_schedule_skip_and_fence_downgrade() {
    let grantor = key_from_seed(140);
    let root_issuer = key_from_seed(141);
    let holder_alpha = key_from_seed(142);
    let holder_beta = key_from_seed(143);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let root_pk = root_issuer.verifying_key().to_bytes();
    let alpha_pk = holder_alpha.verifying_key().to_bytes();
    let beta_pk = holder_beta.verifying_key().to_bytes();

    let pool = vec6(100, 100, 100, 100, 100, 10);
    let demand = vec6(10, 10, 10, 10, 10, 1);

    // Part 1: Kills M-QC10a (post-revocation register_tenant) & M-QC10c (post-revocation schedule_next).
    let rev_lease = mint_lease(&grantor, alpha_pk, 60_000, 1, 41);
    let rev_cap = QuotaCapToken::issue_root(
        "cap-rev",
        "tenant-rev",
        pool,
        &rev_lease,
        &grantor_pk,
        60_000,
        &root_issuer,
        alpha_pk,
    )
    .unwrap();
    let mut rev_sched = DrfScheduler::new(pool).unwrap();
    rev_sched
        .register_tenant(
            "sole-revoked",
            std::slice::from_ref(&rev_cap),
            &root_pk,
            &rev_lease,
            &grantor_pk,
            rev_lease.anchor_local(1_000).unwrap(),
            LeaseFence::new(1),
            demand,
            1_500,
        )
        .unwrap();
    assert!(rev_sched.schedule_next(2_000).is_some());

    let revoked = rev_sched.revoke_lease(&rev_lease.lease_id());
    assert_eq!(revoked.len(), 1);
    assert_eq!(revoked[0].reason, ReclaimReason::LeaseRevoked);
    assert_eq!(rev_sched.pool_remaining(), pool);

    // Kills M-QC10c: schedule_next skips revoked tenant (returns None when only revoked remains).
    assert_eq!(rev_sched.is_tenant_active("sole-revoked", 2_500), Ok(false));
    assert_eq!(rev_sched.schedule_next(2_500), None);
    assert_eq!(rev_sched.pool_remaining(), pool);

    // Kills M-QC10a: registering a tenant with a revoked lease fails closed with LeaseRevoked.
    assert_eq!(
        rev_sched.register_tenant(
            "re-reg-revoked",
            std::slice::from_ref(&rev_cap),
            &root_pk,
            &rev_lease,
            &grantor_pk,
            rev_lease.anchor_local(1_000).unwrap(),
            LeaseFence::new(1),
            demand,
            2_500,
        ),
        Err(QuotaCapError::LeaseRevoked {
            lease_id: rev_lease.lease_id(),
        })
    );
    assert_eq!(
        rev_sched.unregister_tenant("sole-revoked"),
        Ok(ResourceVector::ZERO)
    );
    assert_eq!(
        rev_sched.register_tenant(
            "sole-revoked",
            &[rev_cap],
            &root_pk,
            &rev_lease,
            &grantor_pk,
            rev_lease.anchor_local(1_000).unwrap(),
            LeaseFence::new(1),
            demand,
            2_500,
        ),
        Err(QuotaCapError::LeaseRevoked {
            lease_id: rev_lease.lease_id(),
        })
    );
    assert!(rev_sched.conservation_invariant_holds());

    // Part 2: Kills M-QC6b (post-advance_fence_epoch schedule_next skips fenced tenant).
    let fenced_lease = mint_lease(&grantor, alpha_pk, 60_000, 1, 42);
    let fenced_cap = QuotaCapToken::issue_root(
        "cap-fenced",
        "tenant-fenced",
        pool,
        &fenced_lease,
        &grantor_pk,
        60_000,
        &root_issuer,
        alpha_pk,
    )
    .unwrap();
    let mut fence_sched = DrfScheduler::new(pool).unwrap();
    fence_sched
        .register_tenant(
            "fenced-only",
            &[fenced_cap],
            &root_pk,
            &fenced_lease,
            &grantor_pk,
            fenced_lease.anchor_local(1_000).unwrap(),
            LeaseFence::new(1),
            demand,
            1_500,
        )
        .unwrap();
    assert!(fence_sched.schedule_next(2_000).is_some());
    let fenced_reclaimed = fence_sched
        .advance_fence_epoch(&fenced_lease.lease_id(), 2)
        .unwrap();
    assert_eq!(fenced_reclaimed.len(), 1);
    assert_eq!(fenced_reclaimed[0].reason, ReclaimReason::StaleLeaseEpoch);
    assert_eq!(
        fence_sched.is_tenant_active("fenced-only", 2_500),
        Ok(false)
    );
    assert_eq!(fence_sched.schedule_next(2_500), None);
    assert_eq!(fence_sched.pool_remaining(), pool);
    assert!(fence_sched.conservation_invariant_holds());

    // Part 3: Kills M-QC6c (register_tenant fence-downgrade attack & non-poisoning on failed verify).
    // Identical nonce (43) derives the exact same LeaseId across epochs 1, 2, and 5.
    let epoch_one_lease = mint_lease(&grantor, beta_pk, 60_000, 1, 43);
    let epoch_two_lease = mint_lease(&grantor, beta_pk, 60_000, 2, 43);
    let epoch_five_lease = mint_lease(&grantor, beta_pk, 60_000, 5, 43);
    let shared_lid = epoch_one_lease.lease_id();
    assert_eq!(epoch_two_lease.lease_id(), shared_lid);
    assert_eq!(epoch_five_lease.lease_id(), shared_lid);

    let epoch_one_cap = QuotaCapToken::issue_root(
        "cap-e1",
        "tenant-fence",
        pool,
        &epoch_one_lease,
        &grantor_pk,
        60_000,
        &root_issuer,
        beta_pk,
    )
    .unwrap();
    let epoch_two_cap = QuotaCapToken::issue_root(
        "cap-e2",
        "tenant-fence",
        pool,
        &epoch_two_lease,
        &grantor_pk,
        60_000,
        &root_issuer,
        beta_pk,
    )
    .unwrap();
    let epoch_five_cap = QuotaCapToken::issue_root(
        "cap-e5",
        "tenant-fence",
        pool,
        &epoch_five_lease,
        &grantor_pk,
        60_000,
        &root_issuer,
        beta_pk,
    )
    .unwrap();

    let mut downgrade_sched = DrfScheduler::new(pool).unwrap();
    assert_eq!(
        downgrade_sched.advance_fence_epoch(&shared_lid, 5),
        Ok(Vec::new())
    );

    // Stale epoch-1 token with caller_fence = 1 MUST fail with StaleLeaseEpoch(1, 5).
    assert_eq!(
        downgrade_sched.register_tenant(
            "stale-e1",
            &[epoch_one_cap],
            &root_pk,
            &epoch_one_lease,
            &grantor_pk,
            epoch_one_lease.anchor_local(1_000).unwrap(),
            LeaseFence::new(1),
            demand,
            2_000,
        ),
        Err(QuotaCapError::StaleLeaseEpoch {
            presented: 1,
            active: 5,
        })
    );

    // Valid epoch-5 token with caller_fence = 1 MUST succeed AND preserve active fence 5.
    downgrade_sched
        .register_tenant(
            "valid-e5",
            &[epoch_five_cap],
            &root_pk,
            &epoch_five_lease,
            &grantor_pk,
            epoch_five_lease.anchor_local(1_000).unwrap(),
            LeaseFence::new(1),
            demand,
            2_000,
        )
        .unwrap();

    // Subsequent epoch-2 token with caller_fence = 2 MUST fail against preserved fence 5.
    assert_eq!(
        downgrade_sched.register_tenant(
            "stale-e2",
            &[epoch_two_cap],
            &root_pk,
            &epoch_two_lease,
            &grantor_pk,
            epoch_two_lease.anchor_local(1_000).unwrap(),
            LeaseFence::new(2),
            demand,
            2_000,
        ),
        Err(QuotaCapError::StaleLeaseEpoch {
            presented: 2,
            active: 5,
        })
    );

    // Failed registrations with caller_fence = 999 (both StaleLeaseEpoch and InvalidSignature)
    // MUST NOT poison lease_fences for the underlying LeaseId.
    let poison_lease = mint_lease(&grantor, beta_pk, 60_000, 1, 44);
    let poison_lease_high = mint_lease(&grantor, beta_pk, 60_000, 999, 44);
    assert_eq!(poison_lease_high.lease_id(), poison_lease.lease_id());
    let poison_cap = QuotaCapToken::issue_root(
        "cap-clean",
        "tenant-clean",
        pool,
        &poison_lease,
        &grantor_pk,
        60_000,
        &root_issuer,
        beta_pk,
    )
    .unwrap();
    assert_eq!(
        downgrade_sched.register_tenant(
            "poison-stale-fence",
            std::slice::from_ref(&poison_cap),
            &root_pk,
            &poison_lease,
            &grantor_pk,
            poison_lease.anchor_local(1_000).unwrap(),
            LeaseFence::new(999),
            demand,
            2_000,
        ),
        Err(QuotaCapError::StaleLeaseEpoch {
            presented: 1,
            active: 999,
        })
    );
    let mut forged_high_cap = QuotaCapToken::issue_root(
        "cap-forged-high",
        "tenant-clean",
        pool,
        &poison_lease_high,
        &grantor_pk,
        60_000,
        &root_issuer,
        beta_pk,
    )
    .unwrap();
    forged_high_cap.signature[0] ^= 0xff;
    assert_eq!(
        downgrade_sched.register_tenant(
            "poison-bad-sig",
            &[forged_high_cap],
            &root_pk,
            &poison_lease_high,
            &grantor_pk,
            poison_lease_high.anchor_local(1_000).unwrap(),
            LeaseFence::new(999),
            demand,
            2_000,
        ),
        Err(QuotaCapError::InvalidSignature { depth: 0 })
    );
    assert!(
        downgrade_sched
            .register_tenant(
                "clean-after-forged",
                &[poison_cap],
                &root_pk,
                &poison_lease,
                &grantor_pk,
                poison_lease.anchor_local(1_000).unwrap(),
                LeaseFence::new(1),
                demand,
                2_000,
            )
            .is_ok()
    );
    assert!(downgrade_sched.conservation_invariant_holds());
}

#[test]
fn drf_attenuated_leaf_expiry_and_reclaimed_regressed_clock_no_resurrection() {
    let grantor = key_from_seed(150);
    let root_issuer = key_from_seed(151);
    let parent_holder = key_from_seed(152);
    let leaf_holder = key_from_seed(153);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let root_pk = root_issuer.verifying_key().to_bytes();

    let pool = vec6(100, 100, 100, 100, 100, 10);
    let demand = vec6(10, 10, 10, 10, 10, 1);

    // Parent lease is 60s anchored at t = 1_000 (window deadline = 61_000);
    // attenuated child has 15s TTL (effective deadline = 16_000).
    let lease = mint_lease(
        &grantor,
        parent_holder.verifying_key().to_bytes(),
        60_000,
        1,
        51,
    );
    let window = lease.anchor_local(1_000).unwrap();
    let root = QuotaCapToken::issue_root(
        "root-60s",
        "tenant-short",
        pool,
        &lease,
        &grantor_pk,
        60_000,
        &root_issuer,
        parent_holder.verifying_key().to_bytes(),
    )
    .unwrap();
    let leaf = root
        .attenuate(
            "leaf-15s",
            "tenant-short/worker",
            vec6(50, 50, 50, 50, 50, 5),
            15_000,
            &parent_holder,
            leaf_holder.verifying_key().to_bytes(),
        )
        .unwrap();

    let mut sched = DrfScheduler::new(pool).unwrap();
    sched
        .register_tenant(
            "short",
            &[root, leaf],
            &root_pk,
            &lease,
            &grantor_pk,
            window,
            LeaseFence::new(1),
            demand,
            1_000,
        )
        .unwrap();

    // Active at t = 15_999 (1 ms before effective leaf deadline).
    assert_eq!(sched.is_tenant_active("short", 15_999), Ok(true));
    let grant = sched.schedule_next(15_999).unwrap();
    assert_eq!(grant.tenant_id, "short");
    assert_eq!(grant.granted, demand);
    assert_eq!(sched.tenant_allocated("short"), Some(demand));
    assert!(sched.conservation_invariant_holds());

    // Halted at t = 16_000 even though parent 60s window is still active (kills M-QC5b).
    assert!(!window.is_expired(16_000));
    assert_eq!(sched.is_tenant_active("short", 16_000), Ok(false));
    assert_eq!(sched.schedule_next(16_000), None);
    assert_eq!(
        sched.allocate_for_demand("short", demand, 16_000),
        Err(QuotaCapError::LeaseExpired {
            now_mono_ms: 16_000,
            deadline_mono_ms: 16_000,
        })
    );

    // Idempotent reclaim_expired(16_000) returns full capacity.
    let reclaimed = sched.reclaim_expired(16_000);
    assert_eq!(reclaimed.len(), 1);
    assert_eq!(reclaimed[0].tenant_id, "short");
    assert_eq!(reclaimed[0].lease_id, lease.lease_id());
    assert_eq!(reclaimed[0].reclaimed, demand);
    assert_eq!(reclaimed[0].reason, ReclaimReason::LeaseExpired);
    assert_eq!(sched.reclaim_expired(16_000), Vec::new());
    assert_eq!(sched.tenant_allocated("short"), Some(ResourceVector::ZERO));
    assert_eq!(sched.pool_remaining(), pool);
    assert!(sched.conservation_invariant_holds());

    // BLOCKING-1 Zombie-Reclaim Regression: regressed clocks (5_000 inside [1_000, 16_000)
    // and 0 before anchor) fail closed without resurrecting "short" or leaking capacity.
    assert_eq!(sched.is_tenant_active("short", 5_000), Ok(false));
    assert_eq!(sched.schedule_next(5_000), None);
    assert_eq!(
        sched.allocate_for_demand("short", demand, 5_000),
        Err(QuotaCapError::LeaseExpired {
            now_mono_ms: 5_000,
            deadline_mono_ms: 16_000,
        })
    );
    assert_eq!(sched.is_tenant_active("short", 0), Ok(false));
    assert_eq!(
        sched.allocate_for_demand("short", demand, 0),
        Err(QuotaCapError::LeaseExpired {
            now_mono_ms: 0,
            deadline_mono_ms: 16_000,
        })
    );
    assert_eq!(sched.tenant_allocated("short"), Some(ResourceVector::ZERO));
    assert_eq!(sched.pool_remaining(), pool);
    assert!(sched.conservation_invariant_holds());

    // Precedence & idempotency after expiry reclamation:
    // 1. advance_fence_epoch does NOT double-reclaim, yet surfaces StaleLeaseEpoch (keeps M-QC6a killed).
    assert_eq!(
        sched.advance_fence_epoch(&lease.lease_id(), 2),
        Ok(Vec::new())
    );
    assert_eq!(
        sched.allocate_for_demand("short", demand, 5_000),
        Err(QuotaCapError::StaleLeaseEpoch {
            presented: 1,
            active: 2,
        })
    );
    // 2. revoke_lease does NOT double-reclaim, yet surfaces LeaseRevoked (keeps M-QC10b killed).
    assert_eq!(sched.revoke_lease(&lease.lease_id()), Vec::new());
    assert_eq!(
        sched.allocate_for_demand("short", demand, 5_000),
        Err(QuotaCapError::LeaseRevoked {
            lease_id: lease.lease_id(),
        })
    );
    assert_eq!(sched.pool_remaining(), pool);
    assert!(sched.conservation_invariant_holds());

    // Unregistering a reclaimed tenant returns ZERO and preserves exact conservation.
    assert_eq!(sched.unregister_tenant("short"), Ok(ResourceVector::ZERO));
    assert_eq!(sched.pool_remaining(), pool);
    assert!(sched.conservation_invariant_holds());
}

#[test]
fn issue_root_and_verify_chain_reject_rogue_lease_issuer() {
    let grantor = key_from_seed(70);
    let rogue_grantor = key_from_seed(71);
    let root_issuer = key_from_seed(72);
    let holder = key_from_seed(73);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let rogue_grantor_pk = rogue_grantor.verifying_key().to_bytes();
    let root_pk = root_issuer.verifying_key().to_bytes();
    let holder_pk = holder.verifying_key().to_bytes();
    assert_ne!(grantor_pk, rogue_grantor_pk);

    let limits = vec6(100, 1024, 2048, 1000, 1000, 4);
    let rogue_lease = mint_lease(&rogue_grantor, holder_pk, 60_000, 1, 700);
    assert_eq!(rogue_lease.verify(), Ok(()));
    assert_eq!(rogue_lease.verify_from_issuer(&rogue_grantor_pk), Ok(()));

    // 1. QuotaCapToken::issue_root MUST fail closed when lease issuer != grantor_pk (kills M1c).
    assert_eq!(
        QuotaCapToken::issue_root(
            "tok-rogue-rejected",
            "world/alpha",
            limits,
            &rogue_lease,
            &grantor_pk,
            30_000,
            &root_issuer,
            holder_pk,
        ),
        Err(QuotaCapError::InvalidLease(LeaseError::IssuerMismatch))
    );

    // 2. Build a genuinely signed QuotaCapToken bound to rogue_lease (passing under
    //    rogue_grantor_pk) and assert verify_chain & DrfScheduler::register_tenant
    //    reject it when verified against trusted grantor_pk (kills M1c).
    let rogue_root = QuotaCapToken::issue_root(
        "tok-rogue-bound",
        "world/alpha",
        limits,
        &rogue_lease,
        &rogue_grantor_pk,
        30_000,
        &root_issuer,
        holder_pk,
    )
    .unwrap();
    let rogue_window = LocalLeaseWindow::from_token(&rogue_lease, 1_000).unwrap();
    let fence = LeaseFence::new(1);

    // Control: verifies under rogue_grantor_pk.
    assert_eq!(
        verify_chain(
            std::slice::from_ref(&rogue_root),
            &root_pk,
            &rogue_lease,
            &rogue_grantor_pk,
            &rogue_window,
            &fence,
            |_| false,
            1_500,
        ),
        Ok(&rogue_root)
    );

    // Trusted grantor_pk MUST fail closed with InvalidLease(IssuerMismatch).
    assert_eq!(
        verify_chain(
            std::slice::from_ref(&rogue_root),
            &root_pk,
            &rogue_lease,
            &grantor_pk,
            &rogue_window,
            &fence,
            |_| false,
            1_500,
        ),
        Err(QuotaCapError::InvalidLease(LeaseError::IssuerMismatch))
    );

    let mut sched = DrfScheduler::new(vec6(1_000, 10_000, 20_000, 10_000, 10_000, 16)).unwrap();
    assert_eq!(
        sched.register_tenant(
            "rogue-tenant",
            std::slice::from_ref(&rogue_root),
            &root_pk,
            &rogue_lease,
            &grantor_pk,
            rogue_window,
            LeaseFence::new(1),
            vec6(10, 100, 200, 100, 100, 1),
            1_500,
        ),
        Err(QuotaCapError::InvalidLease(LeaseError::IssuerMismatch))
    );
    assert_eq!(sched.tenant_ids(), Vec::<String>::new());
}

#[test]
fn drf_nonzero_equal_shares_break_ties_by_id_not_registration_order() {
    let grantor = key_from_seed(31);
    let root_issuer = key_from_seed(32);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let root_pk = root_issuer.verifying_key().to_bytes();
    let pool = vec6(8, 12, 10, 10, 10, 10);
    let cpu = vec6(2, 0, 0, 0, 0, 0);
    let ram = vec6(0, 3, 0, 0, 0, 0);

    for (demand_a, demand_b) in [(cpu, ram), (ram, cpu)] {
        for order in [[0, 1], [1, 0]] {
            let tenants = [("a", demand_a, 33_u8), ("b", demand_b, 34_u8)];
            let mut scheduler = DrfScheduler::new(pool).unwrap();
            for index in order {
                let (id, demand, seed) = tenants[index];
                let holder_pk = key_from_seed(seed).verifying_key().to_bytes();
                let lease = mint_lease(&grantor, holder_pk, 60_000, 1, u64::from(seed));
                let cap = QuotaCapToken::issue_root(
                    &format!("cap-{id}"),
                    &format!("tenant-{id}"),
                    pool,
                    &lease,
                    &grantor_pk,
                    60_000,
                    &root_issuer,
                    holder_pk,
                )
                .unwrap();
                scheduler
                    .register_tenant(
                        id,
                        &[cap],
                        &root_pk,
                        &lease,
                        &grantor_pk,
                        lease.anchor_local(1_000).unwrap(),
                        LeaseFence::new(1),
                        demand,
                        1_000,
                    )
                    .unwrap();
            }

            for before_share in [ExactShare::ZERO, ExactShare::new(1, 4).unwrap()] {
                assert_eq!(scheduler.tenant_dominant_share("a"), Some(before_share));
                assert_eq!(scheduler.tenant_dominant_share("b"), Some(before_share));
                let a = scheduler.schedule_next(2_000).unwrap();
                let b = scheduler.schedule_next(2_000).unwrap();
                assert_eq!((a.tenant_id.as_str(), b.tenant_id.as_str()), ("a", "b"));
                assert_eq!(a.new_dominant_share, b.new_dominant_share);
                assert_ne!(a.dominant_dimension, b.dominant_dimension);
                assert!(scheduler.conservation_invariant_holds());
            }
        }
    }
}
