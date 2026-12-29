//! Integration tests for `id_caps::world_scopes::WorldScopes` (`#4409`, `#835`).
//!
//! Verifies protocol role presets, admin authority isolation, raw bit
//! validation, set algebra, `CHAT`->`HISTORY` implication, and delegation
//! attenuation.

use id_caps::world_scopes::WorldScopes;

#[test]
fn world_scopes_role_presets_and_admin_authority_isolation() {
    assert_eq!(WorldScopes::ROLES.len(), 7);
    for role in WorldScopes::ROLES {
        assert!(WorldScopes::from_role(role).is_some());
    }
    assert_eq!(WorldScopes::from_role("unknown"), None);

    assert_eq!(WorldScopes::from_role("spectator"), Some(WorldScopes::JOIN));
    assert_eq!(WorldScopes::from_role("guest"), Some(WorldScopes::GUEST));

    // Admin authority bits are excluded from ALL, but round-trip via from_bits.
    assert!(!WorldScopes::ALL.is_builder());
    assert!(!WorldScopes::ALL.is_moderator());
    assert!(!WorldScopes::ALL.has_admin_authority());

    let recognized = WorldScopes::all_recognized();
    assert!(recognized.is_builder());
    assert!(recognized.is_moderator());
    assert!(recognized.has_admin_authority());
    assert_eq!(WorldScopes::from_bits(recognized.bits()), Some(recognized));
    // Bit 7 (0b1000_0000) is unrecognized and rejected.
    assert_eq!(WorldScopes::from_bits(0b1000_0000), None);
}

#[test]
fn world_scopes_set_algebra_chat_implication_and_attenuation() {
    assert!(WorldScopes::EMPTY.is_empty());
    assert!(!WorldScopes::JOIN.is_empty());

    let joined_input = WorldScopes::JOIN.union(WorldScopes::INPUT);
    assert_eq!(WorldScopes::from_role("player"), Some(joined_input));
    assert_eq!(
        WorldScopes::GUEST.difference(WorldScopes::CHAT),
        joined_input
    );
    assert_eq!(
        WorldScopes::GUEST.intersect(WorldScopes::HISTORY),
        WorldScopes::EMPTY
    );

    // CHAT implies HISTORY and grants chat read access.
    assert!(WorldScopes::CHAT.reads_chat());
    assert!(WorldScopes::HISTORY.reads_chat());
    assert!(!WorldScopes::JOIN.reads_chat());
    assert!(WorldScopes::CHAT.implied().contains(WorldScopes::HISTORY));

    // Delegation requires DELEGATE, keeps JOIN, and allows CHAT -> HISTORY attenuation.
    let delegator = WorldScopes::GUEST.union(WorldScopes::DELEGATE);
    let observer = WorldScopes::JOIN.union(WorldScopes::HISTORY);
    assert_eq!(delegator.attenuate(observer), Some(observer));
    assert_eq!(delegator.attenuate(WorldScopes::CHAT), None);
    assert_eq!(WorldScopes::GUEST.attenuate(WorldScopes::JOIN), None);
    assert_eq!(
        delegator.attenuate(WorldScopes::JOIN.union(WorldScopes::BUILDER)),
        None
    );
}
