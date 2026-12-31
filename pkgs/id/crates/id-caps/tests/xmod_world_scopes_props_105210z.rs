//! Property-based tests for `id_caps::world_scopes::WorldScopes` (#835, #4409).
//!
//! Covers bitmask validation (`from_bits`/`bits`), Boolean lattice laws,
//! `CHAT => HISTORY` implication closure, `attenuate` monotonicity,
//! wire-name and JSON serde round-trips, role presets, and effect gating.

use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn arb_valid_scopes() -> impl Strategy<Value = WorldScopes> {
    (0u8..=WorldScopes::all_recognized().bits())
        .prop_filter_map("valid recognized bitmask", WorldScopes::from_bits)
}

proptest! {
    #[test]
    fn from_bits_accepts_only_recognized_bits_and_roundtrips(raw in any::<u8>()) {
        let mask = WorldScopes::all_recognized().bits();
        let parsed = WorldScopes::from_bits(raw);
        if raw & !mask == 0 {
            prop_assert!(parsed.is_some());
            if let Some(scopes) = parsed {
                prop_assert_eq!(scopes.bits(), raw);
            }
        } else {
            prop_assert!(parsed.is_none());
        }
    }

    #[test]
    fn set_algebra_satisfies_boolean_lattice_laws(
        a in arb_valid_scopes(),
        b in arb_valid_scopes(),
        c in arb_valid_scopes(),
    ) {
        // Commutativity & associativity
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert_eq!(a.union(b).union(c), a.union(b.union(c)));
        prop_assert_eq!(a.intersect(b).intersect(c), a.intersect(b.intersect(c)));

        // Idempotence & absorption
        prop_assert_eq!(a.union(a), a);
        prop_assert_eq!(a.intersect(a), a);
        prop_assert_eq!(a.union(a.intersect(b)), a);
        prop_assert_eq!(a.intersect(a.union(b)), a);

        // Identity & annihilator
        prop_assert_eq!(a.union(WorldScopes::EMPTY), a);
        prop_assert_eq!(a.intersect(WorldScopes::EMPTY), WorldScopes::EMPTY);
        prop_assert_eq!(a.intersect(WorldScopes::all_recognized()), a);

        // Difference partition
        prop_assert_eq!(a.difference(a), WorldScopes::EMPTY);
        prop_assert_eq!(a.difference(b).intersect(b), WorldScopes::EMPTY);
        prop_assert_eq!(a.difference(b).union(a.intersect(b)), a);

        // Partial order
        prop_assert!(a.contains(a));
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.contains(a.intersect(b)));
        if a.contains(b) && b.contains(a) {
            prop_assert_eq!(a, b);
        }
    }

    #[test]
    fn implied_is_a_monotone_closure_and_matches_reads_chat(
        a in arb_valid_scopes(),
        b in arb_valid_scopes(),
    ) {
        let imp = a.implied();
        prop_assert_eq!(imp.implied(), imp);
        prop_assert!(imp.contains(a));
        prop_assert_eq!(a.reads_chat(), imp.contains(WorldScopes::HISTORY));
        prop_assert_eq!(a.has_admin_authority(), a.is_builder() || a.is_moderator());
        prop_assert_eq!(a.is_empty(), a.bits() == 0);

        if a.contains(b) {
            prop_assert!(a.implied().contains(b.implied()));
        }
    }

    #[test]
    fn attenuate_enforces_delegate_join_and_implied_subset(
        parent in arb_valid_scopes(),
        requested in arb_valid_scopes(),
    ) {
        let result = parent.attenuate(requested);
        let should_allow = parent.contains(WorldScopes::DELEGATE)
            && requested.contains(WorldScopes::JOIN)
            && parent.implied().contains(requested);

        if should_allow {
            prop_assert_eq!(result, Some(requested));
            if let Some(child) = result {
                prop_assert!(child.contains(WorldScopes::JOIN));
                prop_assert!(parent.implied().contains(child));
            }
        } else {
            prop_assert_eq!(result, None);
        }
    }

    #[test]
    fn wire_names_and_serde_roundtrip_preserve_valid_scopes(
        scopes in arb_valid_scopes(),
        bad_name in "[a-z]{10,16}",
    ) {
        let names: Vec<&str> = scopes.names().collect();
        prop_assert_eq!(WorldScopes::from_names(names.iter().copied()), Some(scopes));

        // Unknown name always fails closed
        let mut with_bad = names;
        with_bad.push(&bad_name);
        prop_assert_eq!(WorldScopes::from_names(with_bad), None);

        // JSON serde round-trip
        let json_res = serde_json::to_string(&scopes);
        prop_assert!(json_res.is_ok());
        if let Ok(json) = json_res {
            let decoded: Result<WorldScopes, _> = serde_json::from_str(&json);
            prop_assert_eq!(decoded.ok(), Some(scopes));
        }
    }
}

#[test]
fn role_presets_admin_separation_and_chat_effect_gating() {
    assert!(!WorldScopes::ALL.has_admin_authority());
    assert!(WorldScopes::all_recognized().is_builder());
    assert!(WorldScopes::all_recognized().is_moderator());
    assert!(WorldScopes::all_recognized().has_admin_authority());

    for &role in WorldScopes::ROLES {
        let parsed = WorldScopes::from_role(role);
        assert!(parsed.is_some(), "documented role {role} must resolve");
        if let Some(scopes) = parsed {
            assert!(!scopes.is_empty());
            assert!(scopes.contains(WorldScopes::JOIN));
        }
    }
    assert_eq!(WorldScopes::from_role("admin"), None);
    assert_eq!(WorldScopes::from_role(""), None);

    // CHAT implies HISTORY for delegation
    let chat_delegator = WorldScopes::JOIN
        .union(WorldScopes::CHAT)
        .union(WorldScopes::DELEGATE);
    let history_only = WorldScopes::JOIN.union(WorldScopes::HISTORY);
    assert_eq!(chat_delegator.attenuate(history_only), Some(history_only));

    // Effect gating: chat.say requires CHAT; EMPTY allows nothing
    assert!(WorldScopes::CHAT.allows_effect("chat.say"));
    assert!(!WorldScopes::JOIN.allows_effect("chat.say"));
    assert!(!WorldScopes::HISTORY.allows_effect("chat.say"));
    assert!(!WorldScopes::EMPTY.allows_effect("chat.say"));
    assert!(!WorldScopes::EMPTY.allows_effect("world.observe"));
}
