#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::governance::GovernanceScopes;

#[test]
fn moderator_role_and_recognized_bits_round_trip() {
    let mod_scopes = GovernanceScopes::from_role("moderator").unwrap();
    assert!(mod_scopes.is_moderator());
    assert!(!mod_scopes.is_successor());
    assert!(mod_scopes.contains(GovernanceScopes::FLAG));
    assert!(mod_scopes.contains(GovernanceScopes::HIDE));
    assert_eq!(GovernanceScopes::from_role("unknown_role_b94"), None);

    let all = GovernanceScopes::all_recognized();
    assert_eq!(GovernanceScopes::from_bits(all.bits()), Some(all));
    assert_eq!(GovernanceScopes::from_bits(u16::MAX), None);
}

#[test]
fn attenuate_permits_subsets_and_refuses_escalation() {
    assert_eq!(
        GovernanceScopes::FLAG.attenuate(GovernanceScopes::FLAG),
        None
    );
    let held = GovernanceScopes::FLAG
        .union(GovernanceScopes::HIDE)
        .union(GovernanceScopes::DELEGATE);
    assert_eq!(
        held.attenuate(GovernanceScopes::FLAG),
        Some(GovernanceScopes::FLAG)
    );
    assert_eq!(held.attenuate(GovernanceScopes::EXPEL), None);
    assert_eq!(
        held.intersect(GovernanceScopes::HIDE.union(GovernanceScopes::ADMIT)),
        GovernanceScopes::HIDE
    );
}

#[test]
fn from_names_rejects_unknown_entries_and_preserves_successor_flag() {
    assert_eq!(GovernanceScopes::from_names(["not-a-scope"]), None);
    let succ = GovernanceScopes::SUCCEED;
    assert!(succ.is_successor());
    assert!(succ.implied().contains(GovernanceScopes::SUCCEED));
}
