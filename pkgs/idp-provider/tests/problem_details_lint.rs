use idp_provider::problem_details_lint::{ProblemResponse, ProblemRule, is_absolute_uri, lint};

fn resp() -> ProblemResponse {
    ProblemResponse {
        route: "/orders/1".into(),
        status: 422,
        content_type: "application/problem+json".into(),
        body_status: Some(422),
        type_uri: "https://api.example/problems/invalid-order".into(),
        detail: Some("Order total must be positive.".into()),
        client_dereferences_type: false,
        client_dereferences_instance: false,
    }
}

fn rules(r: &ProblemResponse) -> Vec<ProblemRule> {
    lint(r).iter().map(|f| f.rule).collect()
}

#[test]
fn compliant_problem_is_quiet() {
    assert!(lint(&resp()).is_empty());
}

#[test]
fn charset_parameter_is_accepted() {
    let mut r = resp();
    r.content_type = "application/problem+json; charset=utf-8".into();
    assert!(lint(&r).is_empty());
}

#[test]
fn wrong_content_type_fires() {
    let mut r = resp();
    r.content_type = "application/json".into();
    assert_eq!(rules(&r), vec![ProblemRule::WrongContentType]);
}

#[test]
fn status_mismatch_fires_but_absent_status_is_quiet() {
    let mut r = resp();
    r.body_status = Some(400);
    assert_eq!(rules(&r), vec![ProblemRule::StatusMismatch]);
    r.body_status = None;
    assert!(lint(&r).is_empty());
}

#[test]
fn relative_type_fires_about_blank_is_quiet() {
    let mut r = resp();
    r.type_uri = "/problems/invalid-order".into();
    assert_eq!(rules(&r), vec![ProblemRule::TypeNotAbsolute]);
    r.type_uri = "about:blank".into();
    assert!(lint(&r).is_empty());
    assert!(is_absolute_uri("https://example.com/p"));
    assert!(is_absolute_uri("urn:problem:quota"));
    assert!(!is_absolute_uri("problems/relative"));
    assert!(!is_absolute_uri("://nope"));
}

#[test]
fn stack_trace_in_detail_fires() {
    let mut r = resp();
    r.detail = Some("boom\nstack backtrace:\n   0: core::panicking".into());
    assert_eq!(rules(&r), vec![ProblemRule::StackTraceInDetail]);
    r.detail = Some("Traceback (most recent call last): File x".into());
    assert_eq!(rules(&r), vec![ProblemRule::StackTraceInDetail]);
}

#[test]
fn client_dereferencing_fires() {
    let mut r = resp();
    r.client_dereferences_instance = true;
    assert_eq!(rules(&r), vec![ProblemRule::ClientDereferencesUri]);
}
