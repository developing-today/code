//! RFC 9470 step-up authentication challenge conformance tests
//! (issue #24829). Oracle: RFC 9470 §3 — a step-up need is signalled
//! by `401` + `WWW-Authenticate: Bearer
//! error="insufficient_user_authentication"` carrying `acr_values`
//! and/or `max_age`; the challenge follows policy authorization
//! (403 first), and client retries are bounded so step-up cannot
//! loop forever.

use idp_provider::stepup::{StepUpOutcome, StepUpRequirement, evaluate, retry_allowed};

fn req() -> StepUpRequirement {
    StepUpRequirement {
        acr_values: vec!["phr".to_string(), "phrh".to_string()],
        max_age: Some(300),
    }
}

#[test]
fn challenge_carries_error_acr_and_max_age() {
    let challenge = req().challenge();
    assert_eq!(
        challenge,
        "Bearer error=\"insufficient_user_authentication\", \
         acr_values=\"phr phrh\", max_age=\"300\""
    );
}

#[test]
fn challenge_omits_absent_parameters() {
    let bare = StepUpRequirement::default().challenge();
    assert_eq!(bare, "Bearer error=\"insufficient_user_authentication\"");
    let acr_only = StepUpRequirement {
        acr_values: vec!["phr".into()],
        max_age: None,
    }
    .challenge();
    assert_eq!(
        acr_only,
        "Bearer error=\"insufficient_user_authentication\", acr_values=\"phr\""
    );
}

#[test]
fn challenge_round_trips_through_parse() {
    let parsed = StepUpRequirement::parse_challenge(&req().challenge()).expect("step-up challenge");
    assert_eq!(parsed, req());
    // A non-step-up Bearer challenge is not a step-up requirement.
    assert!(StepUpRequirement::parse_challenge("Bearer realm=\"idp\"").is_none());
    assert!(
        StepUpRequirement::parse_challenge("Bearer error=\"invalid_token\"").is_none()
    );
}

#[test]
fn policy_denial_wins_over_step_up() {
    // Even with authentication that would trigger a challenge, a
    // policy-denied caller gets Forbidden — never a challenge.
    let outcome = evaluate(false, &req(), None, None, 1_700_000_000);
    assert_eq!(outcome, StepUpOutcome::Forbidden);
}

#[test]
fn fresh_auth_with_required_acr_is_allowed() {
    let now = 1_700_000_000;
    let outcome = evaluate(true, &req(), Some("phrh"), Some(now - 120), now);
    assert_eq!(outcome, StepUpOutcome::Allow);
}

#[test]
fn stale_or_weak_auth_is_challenged() {
    let now = 1_700_000_000;
    // auth_time older than max_age.
    match evaluate(true, &req(), Some("phr"), Some(now - 301), now) {
        StepUpOutcome::Challenge(h) => assert!(h.contains("insufficient_user_authentication")),
        other => panic!("expected challenge, got {other:?}"),
    }
    // Missing auth_time can never satisfy a freshness requirement.
    assert!(matches!(
        evaluate(true, &req(), Some("phr"), None, now),
        StepUpOutcome::Challenge(_)
    ));
    // An acr below the required set is challenged even when fresh.
    assert!(matches!(
        evaluate(true, &req(), Some("pwd"), Some(now), now),
        StepUpOutcome::Challenge(_)
    ));
    // Boundary: exactly max_age old is still fresh enough.
    assert_eq!(
        evaluate(true, &req(), Some("phr"), Some(now - 300), now),
        StepUpOutcome::Allow
    );
}

#[test]
fn retry_bound_stops_step_up_loops() {
    assert!(retry_allowed(0));
    assert!(retry_allowed(2));
    assert!(!retry_allowed(3));
    assert!(!retry_allowed(100));
}
