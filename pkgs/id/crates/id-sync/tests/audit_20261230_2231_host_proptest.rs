//! Property-based tests for `id_sync::host`: `Availability<T>` predicates,
//! `into_option` conversion, functor identity/composition laws, `Busy`
//! short-circuiting, and `EnvelopeReceived` predicate exclusivity.

use id_sync::host::{Availability, EnvelopeReceived};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn availability_available_predicates_and_functor_laws(
        value in any::<i64>(),
        addend in any::<i64>(),
        factor in any::<i64>(),
    ) {
        let avail = Availability::Available(value);
        prop_assert!(avail.is_available());
        prop_assert!(!avail.is_busy());
        prop_assert_eq!(avail.into_option(), Some(value));

        // Functor identity: map(id) == id
        let identity = Availability::Available(value).map(|x| x);
        prop_assert!(identity.is_available());
        prop_assert_eq!(identity.into_option(), Some(value));

        // Functor composition: map(f).map(g) == map(|x| g(f(x)))
        let chained = Availability::Available(value)
            .map(|x| x.wrapping_add(addend))
            .map(|x| x.wrapping_mul(factor));
        let composed = Availability::Available(value)
            .map(|x| x.wrapping_add(addend).wrapping_mul(factor));
        prop_assert_eq!(chained.into_option(), composed.into_option());
    }

    #[test]
    fn availability_busy_predicates_and_map_short_circuit(delta in any::<i64>()) {
        let busy: Availability<i64> = Availability::Busy;
        prop_assert!(busy.is_busy());
        prop_assert!(!busy.is_available());

        let mut called = false;
        let mapped = busy.map(|x| {
            called = true;
            x.wrapping_add(delta)
        });
        prop_assert!(!called);
        prop_assert!(mapped.is_busy());
        prop_assert!(!mapped.is_available());
        prop_assert_eq!(mapped.into_option(), None);
    }

    #[test]
    fn envelope_received_predicates_are_exhaustive_and_exclusive(is_applied in any::<bool>()) {
        let state = if is_applied {
            EnvelopeReceived::Applied
        } else {
            EnvelopeReceived::Duplicate
        };
        prop_assert_eq!(state.is_applied(), is_applied);
        prop_assert_eq!(state.is_duplicate(), !is_applied);
        prop_assert!(state.is_applied() ^ state.is_duplicate());
        prop_assert_eq!(state, state);
        prop_assert_ne!(EnvelopeReceived::Applied, EnvelopeReceived::Duplicate);
    }
}
