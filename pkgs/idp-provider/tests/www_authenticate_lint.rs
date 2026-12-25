use idp_provider::www_authenticate_lint::{
    AuthRule, ResponseSnapshot, challenge_well_formed, lint,
};

fn resp(route: &str, status: u16, headers: &[(&str, &str)], applies: bool) -> ResponseSnapshot {
    ResponseSnapshot {
        route: route.into(),
        status,
        headers: headers
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        challenge_applies: applies,
    }
}

fn rules(fs: &[idp_provider::www_authenticate_lint::AuthFinding]) -> Vec<AuthRule> {
    fs.iter().map(|f| f.rule).collect()
}

#[test]
fn compliant_401_with_challenge_is_quiet() {
    let rs = vec![resp(
        "/a",
        401,
        &[("WWW-Authenticate", "Bearer realm=\"api\"")],
        true,
    )];
    assert!(lint(&rs).is_empty());
}

#[test]
fn digest_and_basic_challenges_are_well_formed() {
    assert!(challenge_well_formed("Basic realm=\"x\""));
    assert!(challenge_well_formed("Digest qop=\"auth\", nonce=\"abc\""));
    assert!(challenge_well_formed("Bearer"));
}

#[test]
fn missing_challenge_fires() {
    let rs = vec![resp("/a", 401, &[], true)];
    assert_eq!(rules(&lint(&rs)), vec![AuthRule::MissingChallenge]);
}

#[test]
fn empty_or_schemeless_challenge_is_malformed() {
    let rs = vec![
        resp("/a", 401, &[("WWW-Authenticate", "")], true),
        resp("/b", 401, &[("www-authenticate", "\"quoted\"")], true),
    ];
    assert_eq!(
        rules(&lint(&rs)),
        vec![AuthRule::MalformedChallenge, AuthRule::MalformedChallenge]
    );
}

#[test]
fn no_challenge_applies_suggests_forbidden() {
    let rs = vec![resp("/admin", 401, &[], false)];
    let fs = lint(&rs);
    assert!(fs.iter().any(|f| f.rule == AuthRule::ForbiddenSuggested));
    assert!(fs.iter().any(|f| f.rule == AuthRule::MissingChallenge));
}

#[test]
fn proxy_407_requires_proxy_authenticate() {
    let rs = vec![
        resp("/p", 407, &[], true),
        resp(
            "/q",
            407,
            &[("Proxy-Authenticate", "Basic realm=\"proxy\"")],
            true,
        ),
    ];
    assert_eq!(rules(&lint(&rs)), vec![AuthRule::MissingProxyChallenge]);
}

#[test]
fn other_statuses_are_quiet() {
    let rs = vec![resp("/a", 200, &[], false), resp("/b", 403, &[], false)];
    assert!(lint(&rs).is_empty());
}
