#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::world_scopes::WorldScopes;

#[test]
fn world_scopes_roles_and_names_parse_deterministically() {
    for role in WorldScopes::ROLES {
        assert!(WorldScopes::from_role(role).is_some());
    }
    assert_eq!(WorldScopes::from_role("nonexistent"), None);
    let parsed = WorldScopes::from_names(["join", "chat", "input"]).unwrap();
    assert_eq!(parsed, WorldScopes::GUEST);
    assert_eq!(WorldScopes::from_names(["join", "bogus"]), None);
}

#[test]
fn world_scopes_attenuation_forbids_widening_and_invalid_bits() {
    // Attenuation is delegation now: holder must carry DELEGATE, requested
    // must keep JOIN.
    assert_eq!(
        WorldScopes::ALL.attenuate(WorldScopes::JOIN),
        Some(WorldScopes::JOIN)
    );
    assert_eq!(WorldScopes::ALL.attenuate(WorldScopes::MODERATOR), None);
    assert_eq!(WorldScopes::GUEST.attenuate(WorldScopes::JOIN), None);
    assert_eq!(WorldScopes::from_bits(0xFF), None);
    assert_eq!(
        WorldScopes::from_bits(WorldScopes::all_recognized().bits()),
        Some(WorldScopes::all_recognized())
    );
}

#[test]
fn world_scopes_reads_chat_and_allows_effect_match_contract() {
    assert!(!WorldScopes::JOIN.reads_chat());
    assert!(WorldScopes::CHAT.reads_chat());
    assert!(WorldScopes::HISTORY.reads_chat());
    assert!(WorldScopes::JOIN.allows_effect("time.now"));
    assert!(!WorldScopes::EMPTY.allows_effect("time.now"));
}
