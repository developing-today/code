#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::governance::GovernanceScopes;

#[test]
fn governance_scopes_bit_roundtrip_and_unknown_bits_refused() {
    let all = GovernanceScopes::all_recognized();
    assert_eq!(GovernanceScopes::from_bits(all.bits()), Some(all));
    assert_eq!(GovernanceScopes::from_bits(0), Some(GovernanceScopes::EMPTY));
    assert_eq!(GovernanceScopes::from_bits(u16::MAX), None);
}

#[test]
fn governance_attenuation_never_widens_authority() {
    let mod_scopes = GovernanceScopes::MODERATION;
    assert!(mod_scopes.is_moderator());
    assert!(!mod_scopes.is_successor());

    let narrowed = mod_scopes.attenuate(GovernanceScopes::FLAG);
    assert_eq!(narrowed, Some(GovernanceScopes::FLAG));
    assert_eq!(mod_scopes.attenuate(GovernanceScopes::SUCCEED), None);
}

#[test]
fn governance_role_lookup_and_set_algebra() {
    assert!(GovernanceScopes::ROLES.contains(&"moderator"));
    let from_role = GovernanceScopes::from_role("moderator").expect("moderator role exists");
    assert!(from_role.is_moderator());
    assert_eq!(GovernanceScopes::from_role("nonexistent-role"), None);

    let combined = GovernanceScopes::FLAG.union(GovernanceScopes::HIDE);
    assert!(combined.contains(GovernanceScopes::FLAG));
    assert!(combined.contains(GovernanceScopes::HIDE));
    assert_eq!(
        combined.intersect(GovernanceScopes::HIDE),
        GovernanceScopes::HIDE
    );
}
