#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::governance::GovernanceScopes;

#[test]
fn governance_role_and_name_parsing_match_vocabulary() {
    assert_eq!(
        GovernanceScopes::from_role("moderator"),
        Some(GovernanceScopes::MODERATION)
    );
    assert_eq!(GovernanceScopes::from_role("unknown"), None);
    let parsed = GovernanceScopes::from_names(["flag", "hide", "close_report"]).unwrap();
    assert!(parsed.contains(GovernanceScopes::FLAG));
    assert!(parsed.contains(GovernanceScopes::HIDE));
    assert!(parsed.contains(GovernanceScopes::CLOSE_REPORT));
    assert_eq!(GovernanceScopes::from_names(["flag", "bogus"]), None);
}

#[test]
fn governance_attenuate_forbids_escalation_and_unknown_bits() {
    let mod_scopes = GovernanceScopes::MODERATION.union(GovernanceScopes::DELEGATE);
    assert_eq!(
        mod_scopes.attenuate(GovernanceScopes::FLAG),
        Some(GovernanceScopes::FLAG)
    );
    assert_eq!(mod_scopes.attenuate(GovernanceScopes::SUCCEED), None);
    assert_eq!(GovernanceScopes::from_bits(0xFFFF), None);
    assert_eq!(
        GovernanceScopes::from_bits(GovernanceScopes::all_recognized().bits()),
        Some(GovernanceScopes::all_recognized())
    );
}

#[test]
fn governance_union_intersect_and_predicates_are_consistent() {
    let combined = GovernanceScopes::FLAG.union(GovernanceScopes::SUCCEED);
    assert!(combined.is_successor());
    assert!(!combined.is_moderator());
    assert_eq!(
        combined.intersect(GovernanceScopes::MODERATION),
        GovernanceScopes::FLAG
    );
    assert!(GovernanceScopes::MODERATION.is_moderator());
}
