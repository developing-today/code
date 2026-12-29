//! Property-based tests for `id_sync::host` (`Availability<T>` and
//! `EnvelopeReceived` invariants).

use id_sync::host::{Availability, EnvelopeReceived};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn availability_predicates_and_into_option_are_consistent(
        value in any::<i64>(),
        is_avail in any::<bool>(),
    ) {
        let state = if is_avail {
            Availability::Available(value)
        } else {
            Availability::Busy
        };

        prop_assert_eq!(state.is_available(), is_avail);
        prop_assert_eq!(state.is_busy(), !is_avail);
        prop_assert_ne!(state.is_available(), state.is_busy());

        let expected = if is_avail { Some(value) } else { None };
        prop_assert_eq!(state.into_option(), expected);
    }

    #[test]
    fn availability_map_satisfies_functor_laws_and_preserves_busy(
        value in any::<i32>(),
        delta in any::<i32>(),
        factor in any::<i32>(),
    ) {
        // Functor identity on Available.
        let id_mapped = Availability::Available(value).map(|v| v);
        prop_assert_eq!(id_mapped.into_option(), Some(value));

        // Functor composition on Available using wrapping ops (zero overflow).
        let lhs = Availability::Available(value)
            .map(|v| v.wrapping_add(delta))
            .map(|v| v.wrapping_mul(factor));
        let rhs = Availability::Available(value)
            .map(|v| v.wrapping_add(delta).wrapping_mul(factor));
        prop_assert_eq!(lhs.into_option(), rhs.into_option());

        // Busy never invokes the mapping closure and stays Busy.
        let mut invoked = false;
        let busy: Availability<i32> = Availability::Busy;
        let mapped_busy = busy.map(|v| {
            invoked = true;
            v.wrapping_add(delta)
        });
        prop_assert!(!invoked);
        prop_assert!(mapped_busy.is_busy());
        prop_assert_eq!(mapped_busy.into_option(), None);
    }

    #[test]
    fn envelope_received_predicates_partition_variants(is_applied in any::<bool>()) {
        let received = if is_applied {
            EnvelopeReceived::Applied
        } else {
            EnvelopeReceived::Duplicate
        };

        prop_assert_eq!(received.is_applied(), is_applied);
        prop_assert_eq!(received.is_duplicate(), !is_applied);
        prop_assert_ne!(received.is_applied(), received.is_duplicate());

        // Copy / Clone / Eq / Debug stability.
        let copied = received;
        let cloned = received;
        prop_assert_eq!(copied, cloned);
        let received_debug = format!("{received:?}");
        prop_assert!(!received_debug.is_empty());
    }
}
