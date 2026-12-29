use fleet_queue::work::operations::{
    AuthorizationError, AuthorizationPolicy, Grant, Principal, ResourceRef, Verb,
};

#[test]
fn verb_roundtrips_all_tokens() {
    let verbs = [
        Verb::Status,
        Verb::Triage,
        Verb::Start,
        Verb::Resume,
        Verb::Retry,
        Verb::Park,
        Verb::Unblock,
        Verb::Priority,
        Verb::DoNow,
        Verb::Merge,
        Verb::AgentStatus,
    ];
    for verb in verbs {
        let tok = verb.token();
        assert_eq!(Verb::parse(tok), Some(verb));
    }
    assert_eq!(Verb::parse("not-a-verb"), None);
}

#[test]
fn resource_ref_parses_repo_and_number() {
    let r = ResourceRef::parse("developing-today/code#10192").expect("valid ref");
    assert_eq!(r.repo, "developing-today/code");
    assert_eq!(r.number, 10192);
    assert!(ResourceRef::parse("missing-hash").is_none());
    assert!(ResourceRef::parse("developing-today/code#notanumber").is_none());
}

#[test]
fn authorization_policy_enforces_auth_grant_verb_and_repo() {
    let policy = AuthorizationPolicy {
        grants: vec![Grant {
            principal: "alice".to_string(),
            verbs: vec![Verb::Start, Verb::Status],
            repos: vec!["developing-today/code".to_string()],
        }],
    };
    let target = ResourceRef::parse("developing-today/code#10192").unwrap();
    let other = ResourceRef::parse("developing-today/other#1").unwrap();

    assert_eq!(
        policy.authorize(&Principal::unauthenticated("alice"), Verb::Start, &target),
        Err(AuthorizationError::Unauthenticated)
    );
    assert_eq!(
        policy.authorize(&Principal::authenticated("bob"), Verb::Start, &target),
        Err(AuthorizationError::NoGrant)
    );
    assert_eq!(
        policy.authorize(&Principal::authenticated("alice"), Verb::Merge, &target),
        Err(AuthorizationError::VerbDenied)
    );
    assert_eq!(
        policy.authorize(&Principal::authenticated("alice"), Verb::Start, &other),
        Err(AuthorizationError::ResourceDenied)
    );
    assert!(
        policy
            .authorize(&Principal::authenticated("alice"), Verb::Start, &target)
            .is_ok()
    );
}
