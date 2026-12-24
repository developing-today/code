#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::governance::GovernanceScopes;

#[test]
fn governance_scopes_bitmask_round_trip_and_unknown_bits_rejected() {
    let all = GovernanceScopes::all_recognized();
    assert_eq!(GovernanceScopes::from_bits(all.bits()), Some(all));
    assert_eq!(
        GovernanceScopes::from_bits(0),
        Some(GovernanceScopes::EMPTY)
    );
    assert_eq!(GovernanceScopes::from_bits(u16::MAX), None);
}

#[test]
fn governance_scopes_role_lookup_and_predicates() {
    let mod_scopes = GovernanceScopes::from_role("moderator").unwrap();
    assert_eq!(mod_scopes, GovernanceScopes::MODERATION);
    assert!(mod_scopes.is_moderator());
    assert!(!mod_scopes.is_successor());
    assert!(GovernanceScopes::SUCCEED.is_successor());
    assert!(GovernanceScopes::from_role("unknown-role").is_none());
    assert!(GovernanceScopes::ROLES.contains(&"moderator"));
}

#[test]
fn governance_scopes_algebra_and_monotonic_attenuation() {
    let granted = GovernanceScopes::FLAG.union(GovernanceScopes::HIDE);
    assert!(granted.contains(GovernanceScopes::FLAG));
    assert!(granted.contains(GovernanceScopes::HIDE));
    assert!(!granted.contains(GovernanceScopes::EXPEL));

    assert_eq!(
        granted.intersect(GovernanceScopes::HIDE),
        GovernanceScopes::HIDE
    );
    // Attenuation is delegation now: the holder must carry DELEGATE.
    let delegating = granted.union(GovernanceScopes::DELEGATE);
    assert_eq!(
        delegating.attenuate(GovernanceScopes::FLAG),
        Some(GovernanceScopes::FLAG)
    );
    assert_eq!(delegating.attenuate(GovernanceScopes::EXPEL), None);
    assert_eq!(granted.attenuate(GovernanceScopes::FLAG), None);
}

#[test]
fn governance_scopes_from_names_parses_known_and_rejects_unknown() {
    let parsed = GovernanceScopes::from_names(["flag", "hide"]).unwrap();
    assert_eq!(parsed, GovernanceScopes::FLAG.union(GovernanceScopes::HIDE));
    assert!(GovernanceScopes::from_names(["flag", "not_a_scope"]).is_none());
}
