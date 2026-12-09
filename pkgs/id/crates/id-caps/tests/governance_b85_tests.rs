#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::governance::GovernanceScopes;

#[test]
fn moderator_role_and_bit_round_trip() {
    let mod_scopes = GovernanceScopes::from_role("moderator").expect("moderator role must exist");
    assert!(mod_scopes.is_moderator());
    assert!(!mod_scopes.is_successor());
    assert_eq!(GovernanceScopes::from_bits(mod_scopes.bits()), Some(mod_scopes));
    assert!(GovernanceScopes::from_role("nonexistent-role").is_none());
}

#[test]
fn attenuation_permits_subsets_and_refuses_widening() {
    let held = GovernanceScopes::FLAG.union(GovernanceScopes::HIDE);
    assert_eq!(held.attenuate(GovernanceScopes::FLAG), Some(GovernanceScopes::FLAG));
    assert_eq!(held.attenuate(GovernanceScopes::EXPEL), None);
    assert!(held.contains(GovernanceScopes::FLAG));
    assert_eq!(held.intersect(GovernanceScopes::HIDE), GovernanceScopes::HIDE);
}

#[test]
fn unknown_bits_and_unknown_names_are_rejected() {
    let all = GovernanceScopes::all_recognized();
    assert!(GovernanceScopes::from_bits(all.bits()).is_some());
    assert!(GovernanceScopes::from_bits(u16::MAX).is_none());
    assert!(GovernanceScopes::from_names(["totally-unknown-scope"]).is_none());
}
