//! Cross-module property tests for `world_scopes` and `quota_cap::token`.
//!
//! Run telemetry:
//! - Model: Gemini (generic runtime name)
//! - Run UTC: 2026-12-25T20:54:04Z (America/Chicago: 2026-12-25T14:54:04-06:00)
//! - Seed: Gemini|2026-12-25T20:54:04Z|2026-12-25T14:54:04-06:00
//! - Slice: `world_scopes.rs` (#01) x `quota_cap/token.rs` (#02)

use id_caps::quota_cap::is_valid_subscope;
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn arb_scopes() -> impl Strategy<Value = WorldScopes> {
    (0u8..=WorldScopes::all_recognized().bits())
        .prop_filter_map("recognized scope bits", WorldScopes::from_bits)
}

fn arb_segment() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,11}"
}

proptest! {
    #[test]
    fn world_scopes_bits_names_and_boolean_algebra_hold(
        a in arb_scopes(),
        b in arb_scopes(),
        raw in 0u8..=u8::MAX,
    ) {
        prop_assert_eq!(WorldScopes::from_bits(a.bits()), Some(a));
        let names: Vec<&str> = a.names().collect();
        prop_assert_eq!(WorldScopes::from_names(names), Some(a));

        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.union(b).contains(b));
        prop_assert!(a.contains(a.intersect(b)));
        prop_assert!(a.difference(b).intersect(b).is_empty());

        prop_assert_eq!(a.implied().implied(), a.implied());
        if a.contains(WorldScopes::CHAT) {
            prop_assert!(a.implied().contains(WorldScopes::HISTORY));
            prop_assert!(a.reads_chat());
        }

        let recognized_mask = WorldScopes::all_recognized().bits();
        prop_assert_eq!(WorldScopes::from_bits(raw).is_some(), (raw & !recognized_mask) == 0);
    }

    #[test]
    fn world_scopes_attenuation_enforces_delegate_join_and_subset_monotonicity(
        parent in arb_scopes(),
        requested in arb_scopes(),
    ) {
        let attenuated = parent.attenuate(requested);
        let expected_ok = parent.contains(WorldScopes::DELEGATE)
            && requested.contains(WorldScopes::JOIN)
            && parent.implied().contains(requested);
        prop_assert_eq!(attenuated.is_some(), expected_ok);

        if let Some(child) = attenuated {
            prop_assert_eq!(child, requested);
            prop_assert!(parent.implied().contains(child));
            if !parent.is_builder() {
                prop_assert!(!child.is_builder());
            }
            if !parent.is_moderator() {
                prop_assert!(!child.is_moderator());
            }
        }
    }

    #[test]
    fn quota_cap_subscope_guards_delimiters_and_blocks_prefix_collisions(
        root in arb_segment(),
        child_a in arb_segment(),
        child_b in arb_segment(),
        use_colon in any::<bool>(),
    ) {
        let sep = if use_colon { ':' } else { '/' };
        let sub1 = format!("{root}{sep}{child_a}");
        let sub2 = format!("{sub1}/{child_b}");
        let collided = format!("{root}{child_a}");

        prop_assert!(is_valid_subscope(&root, &root));
        prop_assert!(is_valid_subscope(&root, &sub1));
        prop_assert!(is_valid_subscope(&sub1, &sub2));
        prop_assert!(is_valid_subscope(&root, &sub2));
        prop_assert!(!is_valid_subscope(&root, &collided));
        prop_assert!(!is_valid_subscope("", &root));
        prop_assert!(!is_valid_subscope(&root, ""));
        prop_assert!(!is_valid_subscope(&root, &format!("{root}{sep}")), "expected trailing-separator subscope to be invalid");
    }

    #[test]
    fn role_scoped_delegation_aligns_world_scopes_with_quota_subscopes(
        role_idx in 0usize..WorldScopes::ROLES.len(),
        tenant in arb_segment(),
        room in arb_segment(),
    ) {
        let role = WorldScopes::ROLES[role_idx];
        let Some(role_scopes) = WorldScopes::from_role(role) else {
            prop_assert!(false, "every ROLES entry must resolve");
            return Ok(());
        };
        prop_assert!(role_scopes.contains(WorldScopes::JOIN));

        let parent_scope = format!("{tenant}:{role}");
        let child_scope = format!("{parent_scope}/{room}");
        prop_assert!(is_valid_subscope(&parent_scope, &child_scope));

        let delegable = role_scopes.union(WorldScopes::DELEGATE);
        let child_scopes = delegable.attenuate(WorldScopes::JOIN);
        prop_assert_eq!(child_scopes, Some(WorldScopes::JOIN));
    }
}
