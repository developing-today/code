//! Property-based tests for `id_caps::quota_cap` core primitives (`quota_cap/mod.rs`):
//! `ResourceDimension`, `ResourceVector`, `ExactShare`, and `QuotaCapError`.
//!
//! Covers six-vector array/getter bijection, overflow-checked and saturating arithmetic,
//! dominance & `component_min` lattice laws, `AccountQuotas` bridge & strict serde
//! (`#[serde(deny_unknown_fields)]`), exact zero-float `ExactShare` GCD canonicalization
//! and `u128` cross-multiplication total ordering (including `u64::MAX` extremes),
//! `dominant_dimension` deterministic tie-breaking, `max_tasks_fitting` exactness,
//! and fail-closed `QuotaCapError` codes and display formatting.
//!
//! Refs #15577, Refs #557, Refs IDEA-0639, Refs IDEA-0046.

use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use id_caps::account_quota::{
    AccountQuotas, DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES,
    DEFAULT_ACCOUNT_MAX_WORLDS,
};
use id_caps::quota_cap::{
    DEFAULT_LAPTOP_EGRESS_BPS, DEFAULT_LAPTOP_INGRESS_BPS, ExactShare, QuotaCapError,
    RESOURCE_VECTOR_DIMS, ResourceDimension, ResourceVector,
};
use id_caps::world_limits::DEFAULT_WORLD_TOTAL_MEMORY_BYTES;
use proptest::prelude::*;

fn arb_dim() -> impl Strategy<Value = ResourceDimension> {
    prop_oneof![
        Just(ResourceDimension::ComputeFuel),
        Just(ResourceDimension::MemoryBytes),
        Just(ResourceDimension::StorageBytes),
        Just(ResourceDimension::IngressBandwidthBps),
        Just(ResourceDimension::EgressBandwidthBps),
        Just(ResourceDimension::ConcurrentSlots),
    ]
}

fn arb_u64_edge() -> impl Strategy<Value = u64> {
    prop_oneof![
        Just(0u64),
        Just(1u64),
        Just(2u64),
        Just(u64::MAX - 1),
        Just(u64::MAX),
        1u64..=1_000_000u64,
        any::<u64>(),
    ]
}

fn arb_pos_u64_edge() -> impl Strategy<Value = u64> {
    prop_oneof![
        Just(1u64),
        Just(2u64),
        Just(u64::MAX - 1),
        Just(u64::MAX),
        1u64..=1_000_000u64,
        1u64..=u64::MAX,
    ]
}

fn arb_vec() -> impl Strategy<Value = ResourceVector> {
    (
        arb_u64_edge(),
        arb_u64_edge(),
        arb_u64_edge(),
        arb_u64_edge(),
        arb_u64_edge(),
        arb_u64_edge(),
    )
        .prop_map(
            |(
                compute_fuel,
                memory_bytes,
                storage_bytes,
                ingress_bandwidth_bps,
                egress_bandwidth_bps,
                concurrent_slots,
            )| ResourceVector {
                compute_fuel,
                memory_bytes,
                storage_bytes,
                ingress_bandwidth_bps,
                egress_bandwidth_bps,
                concurrent_slots,
            },
        )
}

fn arb_pos_vec() -> impl Strategy<Value = ResourceVector> {
    (
        arb_pos_u64_edge(),
        arb_pos_u64_edge(),
        arb_pos_u64_edge(),
        arb_pos_u64_edge(),
        arb_pos_u64_edge(),
        arb_pos_u64_edge(),
    )
        .prop_map(
            |(
                compute_fuel,
                memory_bytes,
                storage_bytes,
                ingress_bandwidth_bps,
                egress_bandwidth_bps,
                concurrent_slots,
            )| ResourceVector {
                compute_fuel,
                memory_bytes,
                storage_bytes,
                ingress_bandwidth_bps,
                egress_bandwidth_bps,
                concurrent_slots,
            },
        )
}

const fn gcd_u64_ref(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a
}

fn hash_of<T: Hash>(value: &T) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

proptest! {
    #[test]
    fn prop_resource_vector_array_and_zero_predicates(v in arb_vec()) {
        let arr = v.as_array();
        prop_assert_eq!(arr.len(), RESOURCE_VECTOR_DIMS);
        prop_assert_eq!(ResourceVector::from_array(arr), v);

        for (idx, dim) in ResourceDimension::ALL.iter().copied().enumerate() {
            prop_assert_eq!(v.get(dim), arr[idx]);
        }

        let expected_is_zero = arr.iter().all(|&x| x == 0);
        prop_assert_eq!(v.is_zero(), expected_is_zero);

        let expected_first_zero = ResourceDimension::ALL
            .iter()
            .copied()
            .find(|&dim| v.get(dim) == 0);
        prop_assert_eq!(v.first_zero_dimension(), expected_first_zero);
        prop_assert_eq!(v.has_zero_dimension(), expected_first_zero.is_some());
        prop_assert_eq!(v.all_nonzero(), expected_first_zero.is_none());
    }

    #[test]
    fn prop_resource_vector_checked_and_saturating_arithmetic(
        a in arb_vec(),
        b in arb_vec(),
        factor in arb_u64_edge(),
    ) {
        // Commutativity and exact checked_add / checked_sub inverse.
        prop_assert_eq!(a.checked_add(b), b.checked_add(a));
        let manual_add_ok = ResourceDimension::ALL
            .iter()
            .all(|&d| a.get(d).checked_add(b.get(d)).is_some());
        let sum_opt = a.checked_add(b);
        prop_assert_eq!(sum_opt.is_some(), manual_add_ok);
        if let Some(sum) = sum_opt {
            prop_assert_eq!(sum.checked_sub(b), Some(a));
            prop_assert_eq!(sum.checked_sub(a), Some(b));
            prop_assert!(a.is_dominated_by(&sum));
            prop_assert!(b.is_dominated_by(&sum));
        }

        // checked_sub succeeds iff b is dominated by a.
        let sub_opt = a.checked_sub(b);
        prop_assert_eq!(sub_opt.is_some(), b.is_dominated_by(&a));
        let sat = a.saturating_sub(b);
        if let Some(diff) = sub_opt {
            prop_assert_eq!(sat, diff);
            prop_assert_eq!(diff.checked_add(b), Some(a));
        } else {
            for dim in ResourceDimension::ALL {
                prop_assert_eq!(sat.get(dim), a.get(dim).saturating_sub(b.get(dim)));
            }
        }

        // checked_mul_scalar identities and overflow agreement.
        prop_assert_eq!(a.checked_mul_scalar(0), Some(ResourceVector::ZERO));
        prop_assert_eq!(a.checked_mul_scalar(1), Some(a));
        let manual_mul_ok = ResourceDimension::ALL
            .iter()
            .all(|&d| a.get(d).checked_mul(factor).is_some());
        let scaled_opt = a.checked_mul_scalar(factor);
        prop_assert_eq!(scaled_opt.is_some(), manual_mul_ok);
        if let Some(scaled) = scaled_opt {
            for dim in ResourceDimension::ALL {
                prop_assert_eq!(scaled.get(dim), a.get(dim).saturating_mul(factor));
            }
        }
    }

    #[test]
    fn prop_resource_vector_dominance_and_component_min_lattice(
        a in arb_vec(),
        b in arb_vec(),
        c in arb_vec(),
    ) {
        prop_assert!(a.is_dominated_by(&a));
        prop_assert_eq!(a.first_exceeding_dimension(&a), None);

        match a.first_exceeding_dimension(&b) {
            None => {
                prop_assert!(a.is_dominated_by(&b));
                for dim in ResourceDimension::ALL {
                    prop_assert!(a.get(dim) <= b.get(dim));
                }
            }
            Some((exc_dim, sv, cv)) => {
                prop_assert!(!a.is_dominated_by(&b));
                prop_assert_eq!(sv, a.get(exc_dim));
                prop_assert_eq!(cv, b.get(exc_dim));
                prop_assert!(sv > cv);
                for dim in ResourceDimension::ALL {
                    if dim == exc_dim {
                        break;
                    }
                    prop_assert!(a.get(dim) <= b.get(dim));
                }
            }
        }

        // component_min meet-semilattice properties.
        let ab = a.component_min(b);
        prop_assert_eq!(ab, b.component_min(a));
        prop_assert_eq!(a.component_min(a), a);
        prop_assert_eq!(ab.component_min(c), a.component_min(b.component_min(c)));
        prop_assert!(ab.is_dominated_by(&a));
        prop_assert!(ab.is_dominated_by(&b));
        if c.is_dominated_by(&a) && c.is_dominated_by(&b) {
            prop_assert!(c.is_dominated_by(&ab));
        }
    }

    #[test]
    fn prop_resource_vector_account_quotas_bridge_and_strict_serde(
        max_worlds in any::<u32>(),
        max_storage_bytes in arb_u64_edge(),
        max_fuel_per_second in arb_u64_edge(),
        memory_bytes in arb_u64_edge(),
        ingress_bps in arb_u64_edge(),
        egress_bps in arb_u64_edge(),
        extra_key in "[a-z][a-z0-9_]{1,16}",
    ) {
        let quotas = AccountQuotas {
            max_worlds,
            max_storage_bytes,
            max_fuel_per_second,
        };
        let lifted = ResourceVector::from_account_quotas(
            &quotas,
            memory_bytes,
            ingress_bps,
            egress_bps,
        );
        prop_assert_eq!(lifted.compute_fuel, max_fuel_per_second);
        prop_assert_eq!(lifted.memory_bytes, memory_bytes);
        prop_assert_eq!(lifted.storage_bytes, max_storage_bytes);
        prop_assert_eq!(lifted.ingress_bandwidth_bps, ingress_bps);
        prop_assert_eq!(lifted.egress_bandwidth_bps, egress_bps);
        prop_assert_eq!(lifted.concurrent_slots, u64::from(max_worlds));

        let encoded = serde_json::to_value(lifted);
        prop_assert!(encoded.is_ok());
        if let Ok(mut json_val) = encoded {
            let decoded: Result<ResourceVector, _> = serde_json::from_value(json_val.clone());
            prop_assert!(decoded.is_ok());
            if let Ok(rt) = decoded {
                prop_assert_eq!(rt, lifted);
            }

            let known = [
                "compute_fuel",
                "memory_bytes",
                "storage_bytes",
                "ingress_bandwidth_bps",
                "egress_bandwidth_bps",
                "concurrent_slots",
            ];
            if !known.contains(&extra_key.as_str())
                && let Some(obj) = json_val.as_object_mut()
            {
                obj.insert(extra_key, serde_json::json!(1u64));
                let rejected: Result<ResourceVector, _> = serde_json::from_value(json_val);
                prop_assert!(rejected.is_err());
            }
        }
    }

    #[test]
    fn prop_dominant_dimension_fail_closed_and_tie_break(
        usage in arb_vec(),
        pool in arb_vec(),
    ) {
        let res = usage.dominant_dimension(&pool);
        let share_res = usage.dominant_share(&pool);
        if let Some(zero_dim) = pool.first_zero_dimension() {
            prop_assert_eq!(
                res,
                Err(QuotaCapError::ZeroPoolDimension { dimension: zero_dim })
            );
            prop_assert_eq!(
                share_res,
                Err(QuotaCapError::ZeroPoolDimension { dimension: zero_dim })
            );
        } else {
            prop_assert!(res.is_ok());
            prop_assert!(share_res.is_ok());
            if let (Ok((best_dim, best_share)), Ok(only_share)) = (res, share_res) {
                prop_assert_eq!(best_share, only_share);
                let expected_best = ExactShare::new(usage.get(best_dim), pool.get(best_dim));
                prop_assert_eq!(Some(best_share), expected_best);

                let mut seen_best = false;
                for dim in ResourceDimension::ALL {
                    let dim_share = ExactShare::new(usage.get(dim), pool.get(dim));
                    prop_assert!(dim_share.is_some());
                    if let Some(s) = dim_share {
                        prop_assert!(s <= best_share);
                        if dim == best_dim {
                            seen_best = true;
                        } else if !seen_best {
                            // Deterministic earliest-index tie-breaking: earlier dims must be strictly smaller.
                            prop_assert!(s < best_share);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn prop_max_tasks_fitting_exact_upper_bound(
        cap in arb_vec(),
        demand in arb_vec(),
    ) {
        let res = cap.max_tasks_fitting(&demand);
        if demand.is_zero() {
            prop_assert_eq!(res, None);
        } else {
            prop_assert!(res.is_some());
            if let Some(k) = res {
                let fitted = demand.checked_mul_scalar(k);
                prop_assert!(fitted.is_some());
                if let Some(used) = fitted {
                    prop_assert!(used.is_dominated_by(&cap));
                }

                if let Some(k_plus_one) = k.checked_add(1)
                    && let Some(over) = demand.checked_mul_scalar(k_plus_one)
                {
                    prop_assert!(!over.is_dominated_by(&cap));
                }
            }
        }
    }

    #[test]
    fn prop_exact_share_canonical_reduction_and_scaling(
        num in arb_u64_edge(),
        den in arb_pos_u64_edge(),
        dim in arb_dim(),
        scale in 1u64..=1_000u64,
    ) {
        prop_assert_eq!(ExactShare::new(num, 0), None);
        prop_assert_eq!(
            ExactShare::try_new(num, 0, dim),
            Err(QuotaCapError::ZeroPoolDimension { dimension: dim })
        );

        let share_opt = ExactShare::new(num, den);
        prop_assert!(share_opt.is_some());
        prop_assert_eq!(ExactShare::try_new(num, den, dim), Ok(share_opt.unwrap_or(ExactShare::ZERO)));

        if let Some(s) = share_opt {
            if num == 0 {
                prop_assert_eq!(s, ExactShare::ZERO);
                prop_assert_eq!(s.numerator(), 0);
                prop_assert_eq!(s.denominator(), 1);
                prop_assert!(s.is_zero());
                prop_assert!(!s.exceeds_one());
                prop_assert_eq!(format!("{s}"), "0/1");
            } else {
                prop_assert!(!s.is_zero());
                prop_assert!(s.denominator() >= 1);
                prop_assert_eq!(gcd_u64_ref(s.numerator(), s.denominator()), 1);
                prop_assert_eq!(
                    u128::from(s.numerator()) * u128::from(den),
                    u128::from(num) * u128::from(s.denominator())
                );
                prop_assert_eq!(s.exceeds_one(), num > den);
                prop_assert_eq!(format!("{s}"), format!("{}/{}", s.numerator(), s.denominator()));
            }

            if let (Some(sn), Some(sd)) = (num.checked_mul(scale), den.checked_mul(scale))
                && let Some(scaled) = ExactShare::new(sn, sd)
            {
                prop_assert_eq!(scaled, s);
                prop_assert_eq!(scaled.cmp(&s), Ordering::Equal);
                prop_assert_eq!(hash_of(&scaled), hash_of(&s));
            }
        }
    }

    #[test]
    fn prop_exact_share_total_order_and_extreme_u64_safety(
        n1 in arb_u64_edge(),
        d1 in arb_pos_u64_edge(),
        n2 in arb_u64_edge(),
        d2 in arb_pos_u64_edge(),
        n3 in arb_u64_edge(),
        d3 in arb_pos_u64_edge(),
    ) {
        if let (Some(a), Some(b), Some(c)) = (
            ExactShare::new(n1, d1),
            ExactShare::new(n2, d2),
            ExactShare::new(n3, d3),
        ) {
            prop_assert_eq!(a.cmp(&a), Ordering::Equal);
            prop_assert_eq!(a.partial_cmp(&b), Some(a.cmp(&b)));
            prop_assert_eq!(a.cmp(&b), b.cmp(&a).reverse());
            prop_assert_eq!(a.cmp(&b) == Ordering::Equal, a == b);

            let lhs = u128::from(n1) * u128::from(d2);
            let rhs = u128::from(n2) * u128::from(d1);
            prop_assert_eq!(a.cmp(&b), lhs.cmp(&rhs));

            if a <= b && b <= c {
                prop_assert!(a <= c);
            }
        }
    }

    #[test]
    fn prop_resource_dimension_wire_serde_and_rejection(
        dim in arb_dim(),
        unknown in "[a-z][a-z0-9_]{1,24}",
    ) {
        let s = dim.as_str();
        prop_assert_eq!(format!("{dim}"), s);
        let expected_json = format!("\"{s}\"");
        let encoded = serde_json::to_string(&dim);
        prop_assert!(encoded.is_ok());
        if let Ok(json_str) = encoded {
            prop_assert_eq!(json_str.as_str(), expected_json.as_str());
            let decoded: Result<ResourceDimension, _> = serde_json::from_str(&json_str);
            prop_assert_eq!(decoded.ok(), Some(dim));
        }

        let is_known = ResourceDimension::ALL.iter().any(|d| d.as_str() == unknown);
        if !is_known {
            let bad_json = format!("\"{unknown}\"");
            let rejected: Result<ResourceDimension, _> = serde_json::from_str(&bad_json);
            prop_assert!(rejected.is_err());
        }
    }

    #[test]
    fn prop_dominant_share_positive_pool_matches_exceeds_one_iff_exceeds_pool(
        usage in arb_vec(),
        pool in arb_pos_vec(),
    ) {
        let res = usage.dominant_share(&pool);
        prop_assert!(res.is_ok());
        if let Ok(share) = res {
            prop_assert_eq!(share.exceeds_one(), !usage.is_dominated_by(&pool));
            prop_assert_eq!(share.is_zero(), usage.is_zero());
        }
    }
}

#[test]
fn laptop_default_matches_crate_constants_and_nonzero() {
    let d = ResourceVector::laptop_default();
    assert_eq!(d.compute_fuel, DEFAULT_ACCOUNT_MAX_FUEL_PER_SECOND);
    assert_eq!(d.memory_bytes, DEFAULT_WORLD_TOTAL_MEMORY_BYTES);
    assert_eq!(d.storage_bytes, DEFAULT_ACCOUNT_MAX_STORAGE_BYTES);
    assert_eq!(d.ingress_bandwidth_bps, DEFAULT_LAPTOP_INGRESS_BPS);
    assert_eq!(d.egress_bandwidth_bps, DEFAULT_LAPTOP_EGRESS_BPS);
    assert_eq!(d.concurrent_slots, u64::from(DEFAULT_ACCOUNT_MAX_WORLDS));
    assert!(d.all_nonzero());
    assert!(!d.is_zero());
    assert_eq!(d.dominant_share(&d), Ok(ExactShare::ONE));
}

#[test]
fn quota_cap_error_codes_and_display_are_nonempty_and_distinct() {
    let errors: Vec<QuotaCapError> = vec![
        QuotaCapError::UnsupportedVersion { found: 99 },
        QuotaCapError::MissingField { field: "limits" },
        QuotaCapError::UnknownField {
            field: String::from("extra"),
        },
        QuotaCapError::InvalidField {
            field: "scope",
            detail: String::from("empty"),
        },
        QuotaCapError::ZeroLimits,
        QuotaCapError::ZeroTtl,
        QuotaCapError::ZeroPoolDimension {
            dimension: ResourceDimension::ComputeFuel,
        },
        QuotaCapError::WeakPublicKey { field: "issuer_pk" },
        QuotaCapError::InvalidPublicKey { field: "holder_pk" },
        QuotaCapError::TtlExceedsLease {
            token_ttl_ms: 20,
            lease_ttl_ms: 10,
        },
        QuotaCapError::SignerNotParentHolder,
        QuotaCapError::LimitWidening {
            dimension: ResourceDimension::MemoryBytes,
            parent: 10,
            child: 20,
        },
        QuotaCapError::TtlWidening {
            parent_ttl_ms: 10,
            child_ttl_ms: 20,
        },
        QuotaCapError::ScopeWidening {
            parent_scope: String::from("a/b"),
            child_scope: String::from("a/c"),
        },
        QuotaCapError::ChainDepthExceeded {
            depth: 9,
            max_depth: 8,
        },
        QuotaCapError::EmptyChain,
        QuotaCapError::RootHasParentDigest,
        QuotaCapError::UntrustedRootIssuer,
        QuotaCapError::ChainDepthMismatch {
            expected: 1,
            actual: 2,
        },
        QuotaCapError::InvalidSignature { depth: 0 },
        QuotaCapError::ParentDigestMismatch { depth: 1 },
        QuotaCapError::IssuerChainMismatch { depth: 1 },
        QuotaCapError::LeaseMismatch {
            field: "lease_id",
            depth: 0,
        },
        QuotaCapError::StaleLeaseEpoch {
            presented: 1,
            active: 2,
        },
        QuotaCapError::ClockBeforeWindowAnchor {
            anchor_mono_ms: 100,
            now_mono_ms: 50,
        },
        QuotaCapError::LeaseExpired {
            now_mono_ms: 200,
            deadline_mono_ms: 150,
        },
        QuotaCapError::DuplicateTenant {
            tenant_id: String::from("t1"),
        },
        QuotaCapError::UnknownTenant {
            tenant_id: String::from("t2"),
        },
        QuotaCapError::ZeroDemand,
        QuotaCapError::QuotaCeilingExceeded {
            dimension: ResourceDimension::StorageBytes,
            requested_total: 100,
            ceiling: 50,
        },
        QuotaCapError::PoolCapacityExhausted {
            dimension: ResourceDimension::ConcurrentSlots,
            requested: 5,
            available: 2,
        },
        QuotaCapError::OverRelease {
            dimension: ResourceDimension::IngressBandwidthBps,
            allocated: 10,
            released: 20,
        },
        QuotaCapError::FenceEpochRegression {
            current_epoch: 5,
            requested_epoch: 3,
        },
        QuotaCapError::ArithmeticOverflow,
    ];

    let mut codes = BTreeSet::new();
    for err in &errors {
        let code = err.code();
        assert!(!code.is_empty());
        assert!(code.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
        assert!(codes.insert(code), "duplicate error code: {code}");
        let rendered = format!("{err}");
        assert!(!rendered.is_empty());
    }
    assert_eq!(codes.len(), errors.len());
}
