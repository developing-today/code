//! Property-based invariant tests for [`id_worlds::groups::worlds`].
//!
//! Covers [`Isolation::as_str`], [`Markers`] fail-closed defaults, and
//! [`Worlds::empty`] invariants across arbitrary world names and actors.

use id_worlds::groups::Role;
use id_worlds::groups::worlds::{Isolation, Markers, Worlds};
use proptest::prelude::*;

proptest! {
    #[test]
    fn isolation_default_is_isolated_and_wire_names_match(_unit in any::<u8>()) {
        prop_assert_eq!(Isolation::default(), Isolation::Isolated);
        prop_assert_eq!(Isolation::Isolated.as_str(), "isolated");
        prop_assert_eq!(Isolation::Unisolated.as_str(), "unisolated");
    }

    #[test]
    fn markers_default_is_isolated_without_cross_write(_unit in any::<u8>()) {
        let markers = Markers::default();
        prop_assert_eq!(markers.isolation, Isolation::Isolated);
        prop_assert!(!markers.cross_write);
    }

    #[test]
    fn empty_worlds_fails_closed_for_all_queries(
        world in "[a-zA-Z0-9_-]{1,24}",
        key_bytes in any::<[u8; 32]>(),
    ) {
        let worlds = Worlds::empty();
        // `Key` is a plain `[u8; 32]` alias and `Role` has no `Member`
        // variant: the scopes run Pull < Read < Write < Manage < Admin,
        // so fail-closed means every scope is refused.
        let actor = key_bytes;
        prop_assert!(worlds.projection(&world).is_none());
        for scope in [
            Role::Pull,
            Role::Read,
            Role::Write,
            Role::Manage,
            Role::Admin,
        ] {
            prop_assert!(!worlds.may_act(&world, actor, scope));
            prop_assert!(!worlds.holds_here(&world, actor, scope));
        }
        prop_assert!(worlds.authority(&world, &[actor]).is_empty());
        prop_assert_eq!(worlds.markers(&world), Markers::default());
    }
}
