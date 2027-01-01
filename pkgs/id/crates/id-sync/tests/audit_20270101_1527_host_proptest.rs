//! Property-based tests for `id_sync::host` public types and combinators.

use id_sync::host::{Availability, EnvelopeReceived};
use proptest::prelude::*;

proptest! {
    #[test]
    fn availability_predicates_are_mutually_exclusive_and_exhaustive(
        value in any::<i64>(),
        is_avail in prop::bool::ANY,
    ) {
        let item = if is_avail {
            Availability::Available(value)
        } else {
            Availability::Busy
        };

        prop_assert_eq!(item.is_available(), is_avail);
        prop_assert_eq!(item.is_busy(), !is_avail);
        prop_assert_eq!(u8::from(item.is_available()) + u8::from(item.is_busy()), 1);
        prop_assert_eq!(item.into_option(), if is_avail { Some(value) } else { None });
    }

    #[test]
    fn availability_map_preserves_variant_and_transforms_payload(
        value in any::<u32>(),
        delta in any::<u32>(),
        is_avail in prop::bool::ANY,
    ) {
        let item = if is_avail {
            Availability::Available(value)
        } else {
            Availability::Busy
        };

        let mapped = item.map(|v| v.wrapping_add(delta));
        prop_assert_eq!(mapped.is_available(), is_avail);
        prop_assert_eq!(mapped.is_busy(), !is_avail);
        prop_assert_eq!(
            mapped.into_option(),
            if is_avail { Some(value.wrapping_add(delta)) } else { None }
        );
    }

    #[test]
    fn availability_map_identity_and_composition_hold(
        text in "[a-zA-Z0-9_-]{0,32}",
        is_avail in prop::bool::ANY,
    ) {
        let a = if is_avail {
            Availability::Available(text.clone())
        } else {
            Availability::Busy
        };
        let b = if is_avail {
            Availability::Available(text.clone())
        } else {
            Availability::Busy
        };

        let expected = if is_avail { Some(text.len().saturating_mul(2)) } else { None };
        let composed = a.map(|s| s.len()).map(|n| n.saturating_mul(2)).into_option();
        let fused = b.map(|s| s.len().saturating_mul(2)).into_option();
        prop_assert_eq!(composed, expected);
        prop_assert_eq!(fused, expected);
    }

    #[test]
    fn envelope_received_predicates_are_mutually_exclusive(is_applied in prop::bool::ANY) {
        let state = if is_applied {
            EnvelopeReceived::Applied
        } else {
            EnvelopeReceived::Duplicate
        };

        prop_assert_eq!(state.is_applied(), is_applied);
        prop_assert_eq!(state.is_duplicate(), !is_applied);
        prop_assert_eq!(u8::from(state.is_applied()) + u8::from(state.is_duplicate()), 1);
    }
}
