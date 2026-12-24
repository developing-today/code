#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_caps::governance::GovernanceScopes;

#[test]
fn governance_scopes_roles_bits_and_attenuation() {
    let all = GovernanceScopes::all_recognized();
    assert_eq!(GovernanceScopes::from_bits(all.bits()), Some(all));
    assert!(GovernanceScopes::from_bits(u16::MAX).is_none());

    for role in GovernanceScopes::ROLES {
        let scopes = GovernanceScopes::from_role(role).expect("known governance role");
        assert!(all.contains(scopes));
    }
    assert!(GovernanceScopes::from_role("invalid").is_none());

    assert!(GovernanceScopes::MODERATION.is_moderator());
    assert!(GovernanceScopes::SUCCEED.is_successor());
    assert!(!GovernanceScopes::FLAG.is_successor());

    let pair = GovernanceScopes::FLAG.union(GovernanceScopes::HIDE);
    // Attenuation is delegation now: the holder must carry DELEGATE
    // (governance.rs `attenuate`); a plain FLAG|HIDE holder cannot attenuate.
    let delegating = pair.union(GovernanceScopes::DELEGATE);
    assert_eq!(
        delegating.attenuate(GovernanceScopes::FLAG),
        Some(GovernanceScopes::FLAG)
    );
    assert_eq!(delegating.attenuate(GovernanceScopes::EXPEL), None);
    assert_eq!(pair.attenuate(GovernanceScopes::FLAG), None);
    assert_eq!(pair.intersect(GovernanceScopes::MODERATION), pair);

    let parsed = GovernanceScopes::from_names(["flag", "hide"]).unwrap();
    assert_eq!(parsed, pair);
    assert!(GovernanceScopes::from_names(["bogus"]).is_none());
}
