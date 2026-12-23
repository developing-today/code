//! Property-based test suite for `id_caps::quota_cap` six-vector and rational primitives (#15577).
//!
//! Covers `ResourceVector` checked/saturating arithmetic, domination, `component_min`
//! lattice laws, `dominant_dimension` deterministic tie-breaking, `max_tasks_fitting`,
//! and `ExactShare` GCD canonicalization & overflow-free `u128` total ordering.

use std::cmp::Ordering;

use id_caps::quota_cap::{ExactShare, QuotaCapError, ResourceDimension, ResourceVector};
use proptest::prelude::*;

fn arb_vec() -> impl Strategy<Value = ResourceVector> {
    prop::array::uniform6(any::<u64>()).prop_map(ResourceVector::from_array)
}

fn arb_nonzero_vec() -> impl Strategy<Value = ResourceVector> {
    prop::array::uniform6(1u64..=u64::MAX).prop_map(ResourceVector::from_array)
}

fn arb_small_vec() -> impl Strategy<Value = ResourceVector> {
    prop::array::uniform6(0u64..1_000_000).prop_map(ResourceVector::from_array)
}

fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a
}

proptest! {
    #[test]
    fn resource_vector_arithmetic_domination_and_lattice_laws(
        a in arb_vec(),
        b in arb_vec(),
        c in arb_vec(),
    ) {
        // Array bijection
        prop_assert_eq!(ResourceVector::from_array(a.as_array()), a);

        // checked_add / checked_sub exact round-trip when no overflow
        if let Some(sum) = a.checked_add(b) {
            prop_assert_eq!(sum.checked_sub(b), Some(a));
            prop_assert_eq!(sum.checked_sub(a), Some(b));
            prop_assert!(a.is_dominated_by(&sum));
            prop_assert!(b.is_dominated_by(&sum));
        }

        // checked_sub agrees with is_dominated_by and saturating_sub
        prop_assert_eq!(a.checked_sub(b).is_some(), b.is_dominated_by(&a));
        if let Some(diff) = a.checked_sub(b) {
            prop_assert_eq!(a.saturating_sub(b), diff);
        }

        // component_min lattice laws: commutative, associative, idempotent, lower bound
        let min_ab = a.component_min(b);
        prop_assert_eq!(min_ab, b.component_min(a));
        prop_assert_eq!(a.component_min(a), a);
        prop_assert_eq!(min_ab.component_min(c), a.component_min(b.component_min(c)));
        prop_assert!(min_ab.is_dominated_by(&a));
        prop_assert!(min_ab.is_dominated_by(&b));
        prop_assert_eq!(
            a.is_dominated_by(&b),
            a.first_exceeding_dimension(&b).is_none()
        );
    }

    #[test]
    fn dominant_dimension_and_max_tasks_fitting_invariants(
        demand in arb_small_vec(),
        pool in arb_nonzero_vec(),
        zero_dim_idx in 0usize..6,
    ) {
        // Zero pool dimension always fails closed with the earliest zero dimension
        let mut bad_pool_arr = pool.as_array();
        bad_pool_arr[zero_dim_idx] = 0;
        let bad_pool = ResourceVector::from_array(bad_pool_arr);
        prop_assert_eq!(
            demand.dominant_dimension(&bad_pool),
            Err(QuotaCapError::ZeroPoolDimension {
                dimension: ResourceDimension::ALL[zero_dim_idx],
            })
        );

        // Positive pool produces an exact dominant share >= every dimension share
        let (dom_dim, dom_share) = demand.dominant_dimension(&pool).unwrap_or_else(|_| {
            (ResourceDimension::ComputeFuel, ExactShare::ZERO)
        });
        prop_assert_eq!(demand.dominant_share(&pool), Ok(dom_share));
        for dim in ResourceDimension::ALL {
            let dim_share = ExactShare::try_new(demand.get(dim), pool.get(dim), dim);
            prop_assert!(dim_share.is_ok());
            if let Ok(s) = dim_share {
                prop_assert!(s <= dom_share);
                if s == dom_share {
                    // Ties break by earliest ResourceDimension::ALL index
                    prop_assert!(dom_dim <= dim);
                }
            }
        }

        // max_tasks_fitting: None iff demand is zero; otherwise fits * demand <= pool
        match pool.max_tasks_fitting(&demand) {
            None => prop_assert!(demand.is_zero()),
            Some(fits) => {
                prop_assert!(!demand.is_zero());
                if let Some(scaled) = demand.checked_mul_scalar(fits) {
                    prop_assert!(scaled.is_dominated_by(&pool));
                }
                if let Some(next_fits) = fits.checked_add(1) {
                    if let Some(over) = demand.checked_mul_scalar(next_fits) {
                        prop_assert!(!over.is_dominated_by(&pool));
                    }
                }
            }
        }
    }

    #[test]
    fn exact_share_canonicalization_and_overflow_free_total_order(
        n1 in any::<u64>(),
        d1 in 1u64..=u64::MAX,
        n2 in any::<u64>(),
        d2 in 1u64..=u64::MAX,
        n3 in any::<u64>(),
        d3 in 1u64..=u64::MAX,
    ) {
        prop_assert_eq!(ExactShare::new(n1, 0), None);

        let s1 = ExactShare::new(n1, d1).unwrap_or(ExactShare::ZERO);
        let s2 = ExactShare::new(n2, d2).unwrap_or(ExactShare::ZERO);
        let s3 = ExactShare::new(n3, d3).unwrap_or(ExactShare::ZERO);

        // Lowest-terms canonicalization
        if n1 == 0 {
            prop_assert_eq!(s1, ExactShare::ZERO);
            prop_assert!(s1.is_zero());
        } else {
            prop_assert_eq!(gcd(s1.numerator(), s1.denominator()), 1);
        }
        prop_assert_eq!(s1.exceeds_one(), n1 > d1);

        // Total order laws: reflexivity, antisymmetry, transitivity, Eq/Ord agreement
        prop_assert_eq!(s1.cmp(&s1), Ordering::Equal);
        prop_assert_eq!(s1 == s2, s1.cmp(&s2) == Ordering::Equal);
        prop_assert_eq!(s1.cmp(&s2), s2.cmp(&s1).reverse());
        if s1 <= s2 && s2 <= s3 {
            prop_assert!(s1 <= s3);
        }
    }
}
