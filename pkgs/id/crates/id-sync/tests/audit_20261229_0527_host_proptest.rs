//! Property-based tests for `id_sync::host` (`Availability<T>` predicate
//! partitioning, `Option<T>` bijection, functor identity/composition laws,
//! and `EnvelopeReceived` variant invariants).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::host::{Availability, EnvelopeReceived};
use proptest::prelude::*;

fn from_option<T>(opt: Option<T>) -> Availability<T> {
    match opt {
        Some(value) => Availability::Available(value),
        None => Availability::Busy,
    }
}

proptest! {
    #[test]
    fn availability_predicates_and_option_bijection(opt in proptest::option::of(any::<i64>())) {
        let avail = from_option(opt);
        prop_assert_eq!(avail.is_available(), opt.is_some());
        prop_assert_eq!(avail.is_busy(), opt.is_none());
        prop_assert_ne!(avail.is_available(), avail.is_busy());
        prop_assert_eq!(avail.into_option(), opt);
    }

    #[test]
    fn availability_functor_identity_and_composition(
        opt in proptest::option::of(any::<i32>()),
        a in any::<i32>(),
        b in any::<i32>(),
        c in any::<i32>(),
        d in any::<i32>(),
    ) {
        let f = |x: i32| x.wrapping_mul(a).wrapping_add(b);
        let g = |x: i32| x.wrapping_mul(c).wrapping_add(d);

        // Functor identity: map(id) == id
        let id_mapped = from_option(opt).map(|x| x);
        prop_assert_eq!(id_mapped.into_option(), opt);

        // Functor composition: map(f).map(g) == map(g . f)
        let chained = from_option(opt).map(f).map(g);
        let composed = from_option(opt).map(|x| g(f(x)));
        prop_assert_eq!(chained.is_available(), composed.is_available());
        prop_assert_eq!(chained.is_busy(), composed.is_busy());
        prop_assert_eq!(chained.into_option(), composed.into_option());
    }

    #[test]
    fn availability_busy_never_invokes_map_closure(sentinel in any::<u64>()) {
        let mut called = false;
        let busy: Availability<u64> = Availability::Busy;
        let mapped = busy.map(|v| {
            called = true;
            v.wrapping_add(sentinel)
        });
        prop_assert!(!called);
        prop_assert!(mapped.is_busy());
        prop_assert_eq!(mapped.into_option(), None);
    }

    #[test]
    fn envelope_received_predicates_partition_variants(is_applied in any::<bool>()) {
        let outcome = if is_applied {
            EnvelopeReceived::Applied
        } else {
            EnvelopeReceived::Duplicate
        };
        prop_assert_eq!(outcome.is_applied(), is_applied);
        prop_assert_eq!(outcome.is_duplicate(), !is_applied);
        prop_assert_ne!(outcome.is_applied(), outcome.is_duplicate());
        prop_assert_eq!(outcome, outcome);
        let outcome_debug = format!("{:?}", outcome);
        prop_assert!(!outcome_debug.is_empty());
    }
}
