//! Defensive offline-replay verification suite for `id_caps::world_scopes` (Refs #4409).
//!
//! Validates permission scope algebra and authority boundaries:
//! exclusion of admin authority bits (`BUILDER`/`MODERATOR`) from `ALL`,
//! unknown-bit rejection in `from_bits`, monotonic `attenuate` requiring
//! `DELEGATE` and `JOIN`, `CHAT` -> `HISTORY` implication without escalation,
//! role and wire-name fail-closed parsing, and `allows_effect` scope gating.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::world_scopes::WorldScopes;

#[test]
fn admin_authority_bits_are_excluded_from_all_and_preserved_by_from_bits() {
    assert!(!WorldScopes::ALL.is_builder());
    assert!(!WorldScopes::ALL.is_moderator());
    assert!(!WorldScopes::ALL.has_admin_authority());
    assert!(WorldScopes::all_recognized().is_builder());
    assert!(WorldScopes::all_recognized().is_moderator());
    assert!(WorldScopes::all_recognized().has_admin_authority());

    // Every recognized bit roundtrips through from_bits; bit 7 (0b1000_0000) fails closed.
    let all_bits = WorldScopes::all_recognized().bits();
    assert_eq!(
        WorldScopes::from_bits(all_bits),
        Some(WorldScopes::all_recognized())
    );
    assert_eq!(WorldScopes::from_bits(0b1000_0000), None);
    assert_eq!(WorldScopes::from_bits(u8::MAX), None);
}

#[test]
fn attenuate_requires_delegate_keeps_join_and_enforces_monotonic_subset() {
    // Without DELEGATE, attenuation always fails closed.
    assert_eq!(WorldScopes::GUEST.attenuate(WorldScopes::JOIN), None);

    let delegator = WorldScopes::from_role("delegator").unwrap();
    // Dropping JOIN is refused.
    assert_eq!(delegator.attenuate(WorldScopes::CHAT), None);
    assert_eq!(delegator.attenuate(WorldScopes::EMPTY), None);

    // Narrowing to a valid subset keeping JOIN succeeds.
    assert_eq!(
        delegator.attenuate(WorldScopes::JOIN),
        Some(WorldScopes::JOIN)
    );

    // Escalating to BUILDER or MODERATOR from a non-admin delegator is refused.
    assert_eq!(
        delegator.attenuate(WorldScopes::JOIN.union(WorldScopes::BUILDER)),
        None
    );
    assert_eq!(
        delegator.attenuate(WorldScopes::JOIN.union(WorldScopes::MODERATOR)),
        None
    );
}

#[test]
fn chat_implies_history_for_reading_and_attenuation_without_widening() {
    let guest_delegator = WorldScopes::from_role("delegator").unwrap();
    assert!(!guest_delegator.contains(WorldScopes::HISTORY));
    assert!(guest_delegator.implied().contains(WorldScopes::HISTORY));
    assert!(guest_delegator.reads_chat());

    // Delegator with CHAT may delegate observer (JOIN | HISTORY) without CHAT.
    let observer = WorldScopes::from_role("observer").unwrap();
    assert_eq!(guest_delegator.attenuate(observer), Some(observer));
    assert!(observer.reads_chat());
    assert!(!observer.contains(WorldScopes::CHAT));

    // Conversely, HISTORY does not imply CHAT.
    let history_delegator = WorldScopes::JOIN
        .union(WorldScopes::HISTORY)
        .union(WorldScopes::DELEGATE);
    assert_eq!(
        history_delegator.attenuate(WorldScopes::JOIN.union(WorldScopes::CHAT)),
        None
    );
}

#[test]
fn role_presets_and_wire_names_roundtrip_and_reject_unknown_tokens() {
    for &role in WorldScopes::ROLES {
        let scopes = WorldScopes::from_role(role).unwrap();
        assert!(scopes.contains(WorldScopes::JOIN));
        let names: Vec<&str> = scopes.names().collect();
        assert_eq!(WorldScopes::from_names(names), Some(scopes));
    }

    assert_eq!(WorldScopes::from_role("admin"), None);
    assert_eq!(WorldScopes::from_role("GUEST"), None);
    assert_eq!(WorldScopes::from_names(["join", "superuser"]), None);
    assert_eq!(
        WorldScopes::from_names(std::iter::empty::<&str>()),
        Some(WorldScopes::EMPTY)
    );
}

#[test]
fn allows_effect_enforces_chat_history_and_join_scope_boundaries() {
    let spectator = WorldScopes::from_role("spectator").unwrap();
    let observer = WorldScopes::from_role("observer").unwrap();
    let guest = WorldScopes::from_role("guest").unwrap();

    // Empty scopes allow nothing.
    assert!(!WorldScopes::EMPTY.allows_effect("chat.say"));
    assert!(!WorldScopes::EMPTY.allows_effect("chat.history"));
    assert!(!WorldScopes::EMPTY.allows_effect("world.unknown_read"));

    // Spectator can join-gated effects, but cannot read or send chat.
    assert!(spectator.allows_effect("world.unknown_read"));
    assert!(!spectator.allows_effect("chat.history"));
    assert!(!spectator.allows_effect("chat.say"));

    // Observer can read chat history, but cannot send chat.
    assert!(observer.allows_effect("chat.history"));
    assert!(!observer.allows_effect("chat.say"));

    // Guest can both read and send chat.
    assert!(guest.allows_effect("chat.history"));
    assert!(guest.allows_effect("chat.say"));
}

#[test]
fn set_algebra_and_serde_roundtrip_preserve_exact_bits() {
    let a = WorldScopes::JOIN
        .union(WorldScopes::CHAT)
        .union(WorldScopes::INPUT);
    let b = WorldScopes::JOIN.union(WorldScopes::HISTORY);
    assert_eq!(a.intersect(b), WorldScopes::JOIN);
    assert_eq!(a.difference(b), WorldScopes::CHAT.union(WorldScopes::INPUT));
    assert!(WorldScopes::EMPTY.is_empty());
    assert!(!a.is_empty());

    let encoded = serde_json::to_string(&WorldScopes::all_recognized()).unwrap();
    let decoded: WorldScopes = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, WorldScopes::all_recognized());
    assert_eq!(decoded.bits(), WorldScopes::all_recognized().bits());
}
