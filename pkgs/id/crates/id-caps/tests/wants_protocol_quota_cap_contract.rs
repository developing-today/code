//! `WANTS_PROTOCOL.md` vs `id_caps::quota_cap` drift-check contract suite.
//!
//! Pins the public six-vector `ResourceVector`, zero-float `ExactShare`,
//! signed canonical-CBOR `QuotaCapToken` attenuation + `verify_chain`,
//! delimiter-guarded `is_valid_subscope`, and exact `DrfScheduler`
//! conservation/fairness/reclamation contracts (`Refs #20792`, `Refs #20785`,
//! `Refs #28216`).

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash as _, Hasher as _};

use ed25519_dalek::SigningKey;
use id_caps::account_quota::{
    AccountQuotas, DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES,
    DEFAULT_ACCOUNT_MAX_WORLDS,
};
use id_caps::quota_cap::{
    DEFAULT_LAPTOP_EGRESS_BPS, DEFAULT_LAPTOP_INGRESS_BPS, DrfScheduler, ExactShare,
    MAX_QUOTA_CHAIN_DEPTH, MAX_QUOTA_SCOPE_BYTES, MAX_QUOTA_TOKEN_ID_BYTES,
    QUOTA_CAP_DIGEST_DOMAIN, QUOTA_CAP_SIGNING_DOMAIN, QUOTA_CAP_VERSION, QuotaCapError,
    QuotaCapToken, RESOURCE_VECTOR_DIMS, ReclaimReason, ResourceDimension, ResourceVector,
    is_valid_subscope, verify_chain,
};
use id_caps::world_limits::DEFAULT_WORLD_TOTAL_MEMORY_BYTES;
use id_core::canonical_cbor::{CborError, Value, decode_canonical, encode_canonical};
use id_core::jini_lease::{
    LEASE_WIRE_VERSION, LeaseDomain, LeaseFence, LeaseGrant, LeaseId, LeaseToken, LocalLeaseWindow,
};
use proptest::prelude::*;

fn key_from_seed(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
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

fn mint_lease(
    grantor: &SigningKey,
    holder_pk: [u8; 32],
    ttl_ms: u64,
    epoch: u64,
    nonce: u64,
) -> Result<LeaseToken, String> {
    let issuer_pk = grantor.verifying_key().to_bytes();
    let lease_id = LeaseId::derive_deterministic(&issuer_pk, LeaseDomain::Capability, "hub", nonce);
    let digest_byte = u8::try_from(nonce % 251).unwrap_or(1);
    let grant = LeaseGrant {
        version: LEASE_WIRE_VERSION,
        lease_id,
        domain: LeaseDomain::Capability,
        resource_id: "hub".to_owned(),
        scope_id: format!("tenant:{nonce}"),
        scope_digest: [digest_byte; 32],
        issuer_pk,
        holder_pk,
        epoch,
        granted_ttl_ms: ttl_ms,
        renewable: true,
        max_renew_ttl_ms: ttl_ms,
        renewer_delegate_pk: None,
    };
    LeaseToken::sign(grant, grantor).map_err(|err| format!("LeaseToken::sign failed: {err}"))
}

#[test]
fn constants_and_resource_dimension_wire_contract() -> Result<(), String> {
    assert_eq!(RESOURCE_VECTOR_DIMS, 6);
    assert_eq!(DEFAULT_LAPTOP_INGRESS_BPS, 16 * 1024 * 1024);
    assert_eq!(DEFAULT_LAPTOP_EGRESS_BPS, 16 * 1024 * 1024);
    assert_eq!(QUOTA_CAP_VERSION, 1);
    assert_eq!(QUOTA_CAP_SIGNING_DOMAIN, b"id.quota_cap.v1\0");
    assert_eq!(QUOTA_CAP_DIGEST_DOMAIN, b"id.quota_cap.digest.v1\0");
    assert_eq!(MAX_QUOTA_CHAIN_DEPTH, 8);
    assert_eq!(MAX_QUOTA_TOKEN_ID_BYTES, 128);
    assert_eq!(MAX_QUOTA_SCOPE_BYTES, 256);

    let expected_wire = [
        (ResourceDimension::ComputeFuel, "compute_fuel"),
        (ResourceDimension::MemoryBytes, "memory_bytes"),
        (ResourceDimension::StorageBytes, "storage_bytes"),
        (
            ResourceDimension::IngressBandwidthBps,
            "ingress_bandwidth_bps",
        ),
        (
            ResourceDimension::EgressBandwidthBps,
            "egress_bandwidth_bps",
        ),
        (ResourceDimension::ConcurrentSlots, "concurrent_slots"),
    ];
    assert_eq!(ResourceDimension::ALL.len(), expected_wire.len());
    for (dim, (expected_dim, expected_str)) in ResourceDimension::ALL.into_iter().zip(expected_wire)
    {
        assert_eq!(dim, expected_dim);
        assert_eq!(dim.as_str(), expected_str);
        assert_eq!(format!("{dim}"), expected_str);
        let json = serde_json::to_string(&dim)
            .map_err(|err| format!("serialize ResourceDimension failed: {err}"))?;
        assert_eq!(json, format!("\"{expected_str}\""));
        let decoded: ResourceDimension = serde_json::from_str(&json)
            .map_err(|err| format!("deserialize ResourceDimension failed: {err}"))?;
        assert_eq!(decoded, dim);
    }
    Ok(())
}

#[test]
fn resource_vector_defaults_account_bridge_and_dominance() -> Result<(), String> {
    assert!(ResourceVector::ZERO.is_zero());
    assert_eq!(
        ResourceVector::ZERO.first_zero_dimension(),
        Some(ResourceDimension::ComputeFuel)
    );
    assert!(ResourceVector::ZERO.has_zero_dimension());
    assert!(!ResourceVector::ZERO.all_nonzero());
    assert_eq!(
        ResourceVector::laptop_default().max_tasks_fitting(&ResourceVector::ZERO),
        None
    );

    let laptop = ResourceVector::laptop_default();
    assert_eq!(laptop.compute_fuel, DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND);
    assert_eq!(laptop.memory_bytes, DEFAULT_WORLD_TOTAL_MEMORY_BYTES);
    assert_eq!(laptop.storage_bytes, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES);
    assert_eq!(laptop.ingress_bandwidth_bps, DEFAULT_LAPTOP_INGRESS_BPS);
    assert_eq!(laptop.egress_bandwidth_bps, DEFAULT_LAPTOP_EGRESS_BPS);
    assert_eq!(
        laptop.concurrent_slots,
        u64::from(DEFAULT_ACCOUNT_MAX_WORLDS)
    );
    assert!(laptop.all_nonzero());
    assert_eq!(ResourceVector::from_array(laptop.as_array()), laptop);

    let quotas = AccountQuotas::default();
    let bridged = ResourceVector::from_account_quotas(
        &quotas,
        DEFAULT_WORLD_TOTAL_MEMORY_BYTES,
        DEFAULT_LAPTOP_INGRESS_BPS,
        DEFAULT_LAPTOP_EGRESS_BPS,
    );
    assert_eq!(bridged, laptop);

    // Tie-break in dominant_dimension follows ResourceDimension::ALL order.
    let pool = vec6(100, 100, 100, 100, 100, 100);
    let tied = vec6(10, 50, 50, 10, 50, 10);
    let (dom_dim, dom_share) = tied
        .dominant_dimension(&pool)
        .map_err(|err| format!("dominant_dimension failed: {err}"))?;
    assert_eq!(dom_dim, ResourceDimension::MemoryBytes);
    let Some(expected_half) = ExactShare::new(1, 2) else {
        return Err("ExactShare::new(1, 2) unexpectedly returned None".to_owned());
    };
    assert_eq!(dom_share, expected_half);
    assert_eq!(
        tied.dominant_share(&pool)
            .map_err(|err| format!("dominant_share failed: {err}"))?,
        expected_half
    );

    // Zero pool dimension fails closed across all 6 dimensions.
    for (idx, dim) in ResourceDimension::ALL.into_iter().enumerate() {
        let mut arr = [10_u64; RESOURCE_VECTOR_DIMS];
        arr[idx] = 0;
        let bad_pool = ResourceVector::from_array(arr);
        assert_eq!(bad_pool.first_zero_dimension(), Some(dim));
        assert_eq!(
            vec6(1, 1, 1, 1, 1, 1).dominant_dimension(&bad_pool),
            Err(QuotaCapError::ZeroPoolDimension { dimension: dim })
        );
        assert_eq!(
            DrfScheduler::new(bad_pool).err(),
            Some(QuotaCapError::ZeroPoolDimension { dimension: dim })
        );
    }

    // ExactShare u64::MAX precision & zero-denominator guard.
    assert_eq!(ExactShare::new(1, 0), None);
    assert_eq!(
        ExactShare::try_new(1, 0, ResourceDimension::StorageBytes),
        Err(QuotaCapError::ZeroPoolDimension {
            dimension: ResourceDimension::StorageBytes,
        })
    );
    let Some(almost_one) = ExactShare::new(u64::MAX - 1, u64::MAX) else {
        return Err("almost_one returned None".to_owned());
    };
    let Some(exact_one) = ExactShare::new(u64::MAX, u64::MAX) else {
        return Err("exact_one returned None".to_owned());
    };
    assert_eq!(exact_one, ExactShare::ONE);
    assert!(almost_one < exact_one);
    assert!(!almost_one.exceeds_one());
    let Some(over_one) = ExactShare::new(u64::MAX, 1) else {
        return Err("over_one returned None".to_owned());
    };
    assert!(over_one.exceeds_one());
    assert!(over_one > exact_one);
    Ok(())
}

#[test]
fn quota_cap_token_chain_cbor_and_effective_leaf_expiry_contract() -> Result<(), String> {
    let grantor = key_from_seed(21);
    let root_issuer = key_from_seed(22);
    let holder = key_from_seed(23);
    let leaf_holder = key_from_seed(24);
    let outsider = key_from_seed(25);

    let grantor_pk = grantor.verifying_key().to_bytes();
    let root_pk = root_issuer.verifying_key().to_bytes();
    let holder_pk = holder.verifying_key().to_bytes();
    let leaf_holder_pk = leaf_holder.verifying_key().to_bytes();

    let lease = mint_lease(&grantor, holder_pk, 60_000, 1, 42)?;
    let window = lease
        .anchor_local(1_000)
        .map_err(|err| format!("anchor_local failed: {err}"))?;
    let fence = LeaseFence::new(1);
    let limits = ResourceVector::laptop_default();

    let root = QuotaCapToken::issue_root(
        "tok-root",
        "tenant-alpha",
        limits,
        &lease,
        &grantor_pk,
        60_000,
        &root_issuer,
        holder_pk,
    )
    .map_err(|err| format!("issue_root failed: {err}"))?;
    root.verify_self()
        .map_err(|err| format!("root.verify_self failed: {err}"))?;
    assert!(root.fits_account_quotas(&AccountQuotas::default()));
    assert_eq!(root.chain_depth, 0);
    assert_eq!(root.parent_digest, None);

    // Canonical CBOR round-trip and strict rejection of trailing bytes / explicit null / unknown key.
    let root_cbor = root
        .encode_canonical_cbor()
        .map_err(|err| format!("encode_canonical_cbor failed: {err}"))?;
    let decoded_root = QuotaCapToken::decode_canonical_cbor(&root_cbor)
        .map_err(|err| format!("decode_canonical_cbor failed: {err}"))?;
    assert_eq!(decoded_root, root);

    let mut trailing = root_cbor.clone();
    trailing.push(0x00);
    assert_eq!(
        QuotaCapToken::decode_canonical_cbor(&trailing),
        Err(QuotaCapError::Cbor(CborError::TrailingBytes))
    );

    let Value::Map(mut null_entries) =
        decode_canonical(&root_cbor).map_err(|err| format!("decode_canonical failed: {err}"))?
    else {
        return Err("expected CBOR map".to_owned());
    };
    null_entries.push((Value::Text("parent_digest".to_owned()), Value::Null));
    let with_null = encode_canonical(&Value::Map(null_entries))
        .map_err(|err| format!("encode_canonical failed: {err}"))?;
    assert!(matches!(
        QuotaCapToken::decode_canonical_cbor(&with_null),
        Err(QuotaCapError::InvalidField {
            field: "parent_digest",
            ..
        })
    ));

    // Attenuation with narrower limits, delimiter-guarded sub-scope, and shorter TTL.
    let child_limits = vec6(
        limits.compute_fuel / 2,
        limits.memory_bytes / 2,
        limits.storage_bytes / 2,
        limits.ingress_bandwidth_bps / 2,
        limits.egress_bandwidth_bps / 2,
        limits.concurrent_slots / 2,
    );
    let leaf = root
        .attenuate(
            "tok-leaf",
            "tenant-alpha/worker",
            child_limits,
            15_000,
            &holder,
            leaf_holder_pk,
        )
        .map_err(|err| format!("attenuate failed: {err}"))?;
    assert_eq!(leaf.chain_depth, 1);
    assert_eq!(
        leaf.parent_digest,
        Some(
            root.digest()
                .map_err(|err| format!("root.digest failed: {err}"))?
        )
    );

    // Sign-time refusals (#6487): scope escape, wrong signer, TTL widening, limit widening.
    assert!(matches!(
        root.attenuate(
            "tok-escape",
            "tenant-alpha-admin",
            child_limits,
            15_000,
            &holder,
            leaf_holder_pk,
        ),
        Err(QuotaCapError::ScopeWidening { .. })
    ));
    assert_eq!(
        root.attenuate(
            "tok-outsider",
            "tenant-alpha/worker",
            child_limits,
            15_000,
            &outsider,
            leaf_holder_pk,
        ),
        Err(QuotaCapError::SignerNotParentHolder)
    );
    assert_eq!(
        leaf.attenuate(
            "tok-ttl-wide",
            "tenant-alpha/worker:sub",
            child_limits,
            15_001,
            &leaf_holder,
            outsider.verifying_key().to_bytes(),
        ),
        Err(QuotaCapError::TtlWidening {
            parent_ttl_ms: 15_000,
            child_ttl_ms: 15_001,
        })
    );

    // Effective leaf deadline = min(1_000 + 60_000, 1_000 + 15_000) = 16_000.
    let chain = [root, leaf];
    let verified = verify_chain(
        &chain,
        &root_pk,
        &lease,
        &grantor_pk,
        &window,
        &fence,
        |_| false,
        15_999,
    )
    .map_err(|err| format!("verify_chain at 15_999 failed: {err}"))?;
    assert_eq!(verified.token_id, "tok-leaf");

    assert_eq!(
        verify_chain(
            &chain,
            &root_pk,
            &lease,
            &grantor_pk,
            &window,
            &fence,
            |_| false,
            16_000,
        ),
        Err(QuotaCapError::LeaseExpired {
            now_mono_ms: 16_000,
            deadline_mono_ms: 16_000,
        })
    );
    assert_eq!(
        verify_chain(
            &chain,
            &root_pk,
            &lease,
            &grantor_pk,
            &window,
            &fence,
            |_| false,
            999,
        ),
        Err(QuotaCapError::ClockBeforeWindowAnchor {
            anchor_mono_ms: 1_000,
            now_mono_ms: 999,
        })
    );
    assert_eq!(
        verify_chain(
            &chain,
            &root_pk,
            &lease,
            &grantor_pk,
            &window,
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
            &window,
            &LeaseFence::new(2),
            |_| false,
            2_000,
        ),
        Err(QuotaCapError::StaleLeaseEpoch {
            presented: 1,
            active: 2,
        })
    );
    Ok(())
}

#[test]
fn drf_scheduler_fairness_over_release_and_reclamation_contract() -> Result<(), String> {
    let grantor = key_from_seed(31);
    let root_issuer = key_from_seed(32);
    let holder_a = key_from_seed(33);
    let holder_b = key_from_seed(34);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let root_pk = root_issuer.verifying_key().to_bytes();

    // Classic Ghodsi et al. (9 CPU, 18 RAM) pool with 4 auxiliary dimensions.
    let pool = vec6(9, 18, 100, 100, 100, 100);
    let mut sched =
        DrfScheduler::new(pool).map_err(|err| format!("DrfScheduler::new failed: {err}"))?;
    assert_eq!(sched.pool_capacity(), pool);
    assert_eq!(sched.pool_remaining(), pool);
    assert_eq!(sched.pool_allocated(), ResourceVector::ZERO);
    assert!(sched.conservation_invariant_holds());

    let lease_a = mint_lease(
        &grantor,
        holder_a.verifying_key().to_bytes(),
        10_000,
        1,
        101,
    )?;
    let lease_b = mint_lease(
        &grantor,
        holder_b.verifying_key().to_bytes(),
        20_000,
        1,
        102,
    )?;
    let win_a = lease_a
        .anchor_local(1_000)
        .map_err(|err| format!("anchor_local A failed: {err}"))?;
    let win_b = lease_b
        .anchor_local(1_000)
        .map_err(|err| format!("anchor_local B failed: {err}"))?;

    let tok_a = QuotaCapToken::issue_root(
        "tok-a",
        "tenant-a",
        pool,
        &lease_a,
        &grantor_pk,
        10_000,
        &root_issuer,
        holder_a.verifying_key().to_bytes(),
    )
    .map_err(|err| format!("issue_root A failed: {err}"))?;
    let tok_b = QuotaCapToken::issue_root(
        "tok-b",
        "tenant-b",
        pool,
        &lease_b,
        &grantor_pk,
        20_000,
        &root_issuer,
        holder_b.verifying_key().to_bytes(),
    )
    .map_err(|err| format!("issue_root B failed: {err}"))?;

    // Tenant A demands (1, 4, ...); Tenant B demands (3, 1, ...).
    sched
        .register_tenant(
            "tenant-a",
            &[tok_a],
            &root_pk,
            &lease_a,
            &grantor_pk,
            win_a,
            LeaseFence::new(1),
            vec6(1, 4, 1, 1, 1, 1),
            1_000,
        )
        .map_err(|err| format!("register A failed: {err}"))?;
    sched
        .register_tenant(
            "tenant-b",
            &[tok_b],
            &root_pk,
            &lease_b,
            &grantor_pk,
            win_b,
            LeaseFence::new(1),
            vec6(3, 1, 1, 1, 1, 1),
            1_000,
        )
        .map_err(|err| format!("register B failed: {err}"))?;

    assert_eq!(
        sched.tenant_ids(),
        vec!["tenant-a".to_owned(), "tenant-b".to_owned()]
    );
    assert_eq!(
        sched
            .is_tenant_active("tenant-a", 1_500)
            .map_err(|err| format!("is_tenant_active failed: {err}"))?,
        true
    );

    // Schedule to saturation: Ghodsi et al. equilibrium yields 3 tasks for A and 2 tasks for B.
    let grants = sched.schedule_round(1_500, 32);
    assert_eq!(grants.len(), 5);
    assert_eq!(grants[0].tenant_id, "tenant-a"); // lexicographic tie-break at 0/1
    assert_eq!(sched.tenant_tasks_allocated("tenant-a"), Some(3));
    assert_eq!(sched.tenant_tasks_allocated("tenant-b"), Some(2));
    assert_eq!(
        sched.tenant_allocated("tenant-a"),
        Some(vec6(3, 12, 3, 3, 3, 3))
    );
    assert_eq!(
        sched.tenant_allocated("tenant-b"),
        Some(vec6(6, 2, 2, 2, 2, 2))
    );
    assert!(sched.conservation_invariant_holds());

    // Fail-closed OverRelease must reject without mutating state.
    let before_rem = sched.pool_remaining();
    assert_eq!(
        sched.release_allocation("tenant-a", vec6(4, 0, 0, 0, 0, 0)),
        Err(QuotaCapError::OverRelease {
            dimension: ResourceDimension::ComputeFuel,
            allocated: 3,
            released: 4,
        })
    );
    assert_eq!(sched.pool_remaining(), before_rem);
    assert!(sched.conservation_invariant_holds());

    // Fence epoch regression rejected; monotonic advance reclaims B.
    assert_eq!(
        sched.advance_fence_epoch(&lease_b.lease_id(), 0),
        Err(QuotaCapError::FenceEpochRegression {
            current_epoch: 1,
            requested_epoch: 0,
        })
    );
    let fenced = sched
        .advance_fence_epoch(&lease_b.lease_id(), 2)
        .map_err(|err| format!("advance_fence_epoch failed: {err}"))?;
    assert_eq!(fenced.len(), 1);
    assert_eq!(fenced[0].tenant_id, "tenant-b");
    assert_eq!(fenced[0].reason, ReclaimReason::StaleLeaseEpoch);
    assert_eq!(fenced[0].reclaimed, vec6(6, 2, 2, 2, 2, 2));
    assert!(sched.conservation_invariant_holds());

    // Idempotent expiry reclamation for A at t = 11_000.
    let expired = sched.reclaim_expired(11_000);
    assert_eq!(expired.len(), 1);
    assert_eq!(expired[0].tenant_id, "tenant-a");
    assert_eq!(expired[0].reason, ReclaimReason::LeaseExpired);
    assert_eq!(sched.pool_remaining(), pool);
    assert!(sched.conservation_invariant_holds());
    // Second call is idempotent (empty).
    assert!(sched.reclaim_expired(11_000).is_empty());
    // Even if clock rewinds, reclaimed tenant stays inactive.
    assert_eq!(
        sched
            .is_tenant_active("tenant-a", 2_000)
            .map_err(|err| format!("is_tenant_active after reclaim failed: {err}"))?,
        false
    );

    // Error code stability spot check.
    assert_eq!(QuotaCapError::ZeroLimits.code(), "zero_limits");
    assert_eq!(QuotaCapError::ZeroTtl.code(), "zero_ttl");
    assert_eq!(QuotaCapError::EmptyChain.code(), "empty_chain");
    assert_eq!(QuotaCapError::ZeroDemand.code(), "zero_demand");
    assert_eq!(
        QuotaCapError::ArithmeticOverflow.code(),
        "arithmetic_overflow"
    );
    Ok(())
}

fn arb_positive_vec() -> impl Strategy<Value = ResourceVector> {
    (
        1_u64..=10_000,
        1_u64..=10_000,
        1_u64..=10_000,
        1_u64..=10_000,
        1_u64..=10_000,
        1_u64..=10_000,
    )
        .prop_map(|(a, b, c, d, e, f)| vec6(a, b, c, d, e, f))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_exact_share_canonical_total_order_and_u128_precision(
        n1 in 0_u64..=100_000,
        d1 in 1_u64..=100_000,
        n2 in 0_u64..=100_000,
        d2 in 1_u64..=100_000,
        scale in 1_u64..=1_000,
    ) {
        let Some(s1) = ExactShare::new(n1, d1) else {
            return Err(TestCaseError::fail("ExactShare::new returned None for d1 >= 1"));
        };
        let Some(s1_scaled) = ExactShare::new(n1 * scale, d1 * scale) else {
            return Err(TestCaseError::fail("ExactShare::new scaled returned None"));
        };
        let Some(s2) = ExactShare::new(n2, d2) else {
            return Err(TestCaseError::fail("ExactShare::new returned None for d2 >= 1"));
        };

        prop_assert_eq!(s1, s1_scaled);
        prop_assert_eq!(hash_of(&s1), hash_of(&s1_scaled));
        prop_assert_eq!(s1.is_zero(), n1 == 0);
        prop_assert_eq!(s1.exceeds_one(), n1 > d1);

        let lhs = u128::from(n1) * u128::from(d2);
        let rhs = u128::from(n2) * u128::from(d1);
        prop_assert_eq!(s1.cmp(&s2), lhs.cmp(&rhs));
        prop_assert_eq!(s1 == s2, lhs == rhs);
    }

    #[test]
    fn prop_resource_vector_arithmetic_dominance_and_dominant_dimension(
        a in arb_positive_vec(),
        b in arb_positive_vec(),
    ) {
        prop_assert_eq!(ResourceVector::from_array(a.as_array()), a);
        let min_v = a.component_min(b);
        prop_assert!(min_v.is_dominated_by(&a));
        prop_assert!(min_v.is_dominated_by(&b));

        let Some(sum) = a.checked_add(b) else {
            return Err(TestCaseError::fail("bounded positive vectors should not overflow"));
        };
        prop_assert_eq!(sum.checked_sub(b), Some(a));
        prop_assert_eq!(sum.saturating_sub(b), a);
        prop_assert!(a.is_dominated_by(&sum));

        let Ok((dom_dim, dom_share)) = a.dominant_dimension(&sum) else {
            return Err(TestCaseError::fail("dominant_dimension failed on positive pool"));
        };
        prop_assert!(!dom_share.exceeds_one());
        for dim in ResourceDimension::ALL {
            let Ok(dim_share) = ExactShare::try_new(a.get(dim), sum.get(dim), dim) else {
                return Err(TestCaseError::fail("try_new failed on positive pool"));
            };
            prop_assert!(dim_share <= dom_share);
        }
        let Ok(check_share) = ExactShare::try_new(a.get(dom_dim), sum.get(dom_dim), dom_dim) else {
            return Err(TestCaseError::fail("try_new failed for dom_dim"));
        };
        prop_assert_eq!(check_share, dom_share);
    }

    #[test]
    fn prop_is_valid_subscope_delimiter_guard_and_reflexivity(
        parent in "[a-z0-9_-]{1,16}",
        suffix in "[a-z0-9_-]{1,16}",
    ) {
        prop_assert!(is_valid_subscope(&parent, &parent));
        prop_assert!(is_valid_subscope(&parent, &format!("{parent}/{suffix}")), "expected match");
        prop_assert!(is_valid_subscope(&parent, &format!("{parent}:{suffix}")), "expected match");
        // Prefix-collision escape without '/' or ':' delimiter must fail.
        prop_assert!(!is_valid_subscope(&parent, &format!("{parent}{suffix}")), "expected match");
        // Trailing delimiter with empty suffix must fail.
        prop_assert!(!is_valid_subscope(&parent, &format!("{parent}/")), "expected match");
        prop_assert!(!is_valid_subscope(&parent, &format!("{parent}:")), "expected match");
        prop_assert!(!is_valid_subscope("", &parent));
        prop_assert!(!is_valid_subscope(&parent, ""));
    }

    #[test]
    fn prop_quota_cap_token_cbor_roundtrip_and_attenuation_monotonicity(
        root_ttl in 2_u64..=60_000,
        child_ttl_frac in 1_u64..=100,
        limits in arb_positive_vec(),
    ) {
        let grantor = key_from_seed(41);
        let root_issuer = key_from_seed(42);
        let holder = key_from_seed(43);
        let child_holder = key_from_seed(44);
        let grantor_pk = grantor.verifying_key().to_bytes();
        let root_pk = root_issuer.verifying_key().to_bytes();
        let holder_pk = holder.verifying_key().to_bytes();
        let child_holder_pk = child_holder.verifying_key().to_bytes();

        let Ok(lease) = mint_lease(&grantor, holder_pk, root_ttl, 1, 7) else {
            return Err(TestCaseError::fail("mint_lease failed"));
        };
        let Ok(window) = lease.anchor_local(100) else {
            return Err(TestCaseError::fail("anchor_local failed"));
        };
        let Ok(root) = QuotaCapToken::issue_root(
            "tok-r",
            "org-a",
            limits,
            &lease,
            &grantor_pk,
            root_ttl,
            &root_issuer,
            holder_pk,
        ) else {
            return Err(TestCaseError::fail("issue_root failed"));
        };

        let Ok(encoded) = root.encode_canonical_cbor() else {
            return Err(TestCaseError::fail("encode_canonical_cbor failed"));
        };
        let Ok(decoded) = QuotaCapToken::decode_canonical_cbor(&encoded) else {
            return Err(TestCaseError::fail("decode_canonical_cbor failed"));
        };
        prop_assert_eq!(&decoded, &root);

        let child_ttl = ((root_ttl * child_ttl_frac) / 100).max(1).min(root_ttl);
        let child_limits = vec6(
            (limits.compute_fuel / 2).max(1),
            (limits.memory_bytes / 2).max(1),
            (limits.storage_bytes / 2).max(1),
            (limits.ingress_bandwidth_bps / 2).max(1),
            (limits.egress_bandwidth_bps / 2).max(1),
            (limits.concurrent_slots / 2).max(1),
        )
        .component_min(limits);

        let Ok(child) = root.attenuate(
            "tok-c",
            "org-a/team-1",
            child_limits,
            child_ttl,
            &holder,
            child_holder_pk,
        ) else {
            return Err(TestCaseError::fail("attenuate failed"));
        };
        let fence = LeaseFence::new(1);
        let chain = [root, child];
        let effective_deadline = 100_u64.saturating_add(child_ttl);
        let Ok(leaf) = verify_chain(
            &chain,
            &root_pk,
            &lease,
            &grantor_pk,
            &window,
            &fence,
            |_| false,
            effective_deadline.saturating_sub(1),
        ) else {
            return Err(TestCaseError::fail("verify_chain failed before effective deadline"));
        };
        prop_assert_eq!(leaf.granted_ttl_ms, child_ttl);
        prop_assert_eq!(
            verify_chain(
                &chain,
                &root_pk,
                &lease,
                &grantor_pk,
                &window,
                &fence,
                |_| false,
                effective_deadline,
            ),
            Err(QuotaCapError::LeaseExpired {
                now_mono_ms: effective_deadline,
                deadline_mono_ms: effective_deadline,
            })
        );
    }

    #[test]
    fn prop_drf_scheduler_conservation_fairness_and_reclamation(
        pool_scale in 10_u64..=50,
        demand_a_cpu in 1_u64..=5,
        demand_a_mem in 1_u64..=5,
        demand_b_cpu in 1_u64..=5,
        demand_b_mem in 1_u64..=5,
    ) {
        let grantor = key_from_seed(51);
        let root_issuer = key_from_seed(52);
        let holder_a = key_from_seed(53);
        let holder_b = key_from_seed(54);
        let grantor_pk = grantor.verifying_key().to_bytes();
        let root_pk = root_issuer.verifying_key().to_bytes();

        let pool = vec6(
            pool_scale * 2,
            pool_scale * 2,
            pool_scale * 4,
            pool_scale * 4,
            pool_scale * 4,
            pool_scale * 4,
        );
        let Ok(mut sched) = DrfScheduler::new(pool) else {
            return Err(TestCaseError::fail("DrfScheduler::new failed"));
        };
        let Ok(lease_a) = mint_lease(&grantor, holder_a.verifying_key().to_bytes(), 5_000, 1, 1) else {
            return Err(TestCaseError::fail("mint_lease A failed"));
        };
        let Ok(lease_b) = mint_lease(&grantor, holder_b.verifying_key().to_bytes(), 5_000, 1, 2) else {
            return Err(TestCaseError::fail("mint_lease B failed"));
        };
        let Ok(win_a) = lease_a.anchor_local(100) else {
            return Err(TestCaseError::fail("anchor_local A failed"));
        };
        let Ok(win_b) = lease_b.anchor_local(100) else {
            return Err(TestCaseError::fail("anchor_local B failed"));
        };
        let Ok(tok_a) = QuotaCapToken::issue_root(
            "tok-a",
            "t-a",
            pool,
            &lease_a,
            &grantor_pk,
            5_000,
            &root_issuer,
            holder_a.verifying_key().to_bytes(),
        ) else {
            return Err(TestCaseError::fail("issue_root A failed"));
        };
        let Ok(tok_b) = QuotaCapToken::issue_root(
            "tok-b",
            "t-b",
            pool,
            &lease_b,
            &grantor_pk,
            5_000,
            &root_issuer,
            holder_b.verifying_key().to_bytes(),
        ) else {
            return Err(TestCaseError::fail("issue_root B failed"));
        };

        let Ok(()) = sched.register_tenant(
            "t-a",
            &[tok_a],
            &root_pk,
            &lease_a,
            &grantor_pk,
            win_a,
            LeaseFence::new(1),
            vec6(demand_a_cpu, demand_a_mem, 1, 1, 1, 1),
            100,
        ) else {
            return Err(TestCaseError::fail("register_tenant A failed"));
        };
        let Ok(()) = sched.register_tenant(
            "t-b",
            &[tok_b],
            &root_pk,
            &lease_b,
            &grantor_pk,
            win_b,
            LeaseFence::new(1),
            vec6(demand_b_cpu, demand_b_mem, 1, 1, 1, 1),
            100,
        ) else {
            return Err(TestCaseError::fail("register_tenant B failed"));
        };

        let _grants = sched.schedule_round(200, 128);
        prop_assert!(sched.conservation_invariant_holds());

        let _revoked = sched.revoke_lease(&lease_a.lease_id());
        prop_assert!(sched.conservation_invariant_holds());
        prop_assert_eq!(sched.tenant_allocated("t-a"), Some(ResourceVector::ZERO));

        let _expired = sched.reclaim_expired(5_100);
        prop_assert!(sched.conservation_invariant_holds());
        prop_assert_eq!(sched.pool_remaining(), pool);
    }
}
