use idp_provider::redirect_policy_lint::{
    RedirectKind, RedirectRule, RedirectRuleSpec, lint_redirect,
};

fn r(name: &str, kind: RedirectKind, status: u16) -> RedirectRuleSpec {
    RedirectRuleSpec {
        name: name.into(),
        kind,
        status,
    }
}

#[test]
fn mutating_api_307_and_308_pass() {
    assert!(lint_redirect(&r("a", RedirectKind::MutatingApi, 307)).is_empty());
    assert!(lint_redirect(&r("a", RedirectKind::MutatingApi, 308)).is_empty());
}

#[test]
fn mutating_api_301_and_302_are_flagged() {
    for st in [301, 302, 303] {
        let f = lint_redirect(&r("a", RedirectKind::MutatingApi, st));
        assert!(
            f.iter()
                .any(|x| x.rule == RedirectRule::MutatingRedirectNot307Or308),
            "status {st}"
        );
    }
}

#[test]
fn form_post_303_passes() {
    assert!(lint_redirect(&r("f", RedirectKind::FormPost, 303)).is_empty());
}

#[test]
fn form_post_non_303_is_flagged() {
    for st in [301, 302, 307, 308] {
        let f = lint_redirect(&r("f", RedirectKind::FormPost, st));
        assert!(
            f.iter().any(|x| x.rule == RedirectRule::FormRedirectNot303),
            "status {st}"
        );
    }
}

#[test]
fn read_only_get_is_unrestricted() {
    assert!(lint_redirect(&r("g", RedirectKind::ReadOnlyGet, 301)).is_empty());
}
